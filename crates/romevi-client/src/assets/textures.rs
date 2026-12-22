// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Streamed textures (`.dds`) in this game. The session thread hears which files are placed and
//! the server's replacement map, and works out the names to bind; the texture thread
//! (`romevi-textures`) builds the store and alias files ([`build`]); the game's main thread
//! asks the game to load and bind them, one step a frame ([`tick`], through
//! `romevi_game::texture_store`).

mod build;

use super::place::{Mount, Placed};
use super::shared;
use romevi_game::image::Image;
use romevi_game::texture_store::{self, AliasFile, Binding, Progress, Routes, StoreFile, Wanted};
use romevi_session::order::TextureReplacement;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

/// The extension of a streamed texture, as its key names it (`dds:ad_summer`).
const KEY_PREFIX: &str = "dds:";
/// How often the main thread checks that the game still holds our stores and table.
const WATCH_EVERY: Duration = Duration::from_secs(1);

/// What the threads share of the textures (inside [`shared::Shared`]).
#[derive(Debug, Default)]
pub struct Textures {
    /// Where the files are written, as this machine and as the game name the folder.
    folder: Option<(PathBuf, String)>,
    /// The placed `.dds` files: the texture's name (lowercase), its content hash, its file,
    /// and whether `replace` lists it.
    files: Vec<(String, String, PathBuf, bool)>,
    /// The server's replacement map.
    map: Vec<TextureReplacement>,
    /// What the main thread hands the game: the stores built, the names to bind, the table.
    stores: Vec<StoreFile>,
    bindings: Vec<Binding>,
    alias: Option<AliasFile>,
    /// What the game holds, kept for the game's life.
    routes: Routes,
    /// The pairs the texture thread was asked to write last.
    asked: Option<Vec<(u64, u64)>>,
    /// Jobs sent to the texture thread and not finished.
    building: usize,
    /// Something changed since the last step.
    dirty: bool,
    watched: Option<Instant>,
    /// The last step's progress.
    progress: Option<Progress>,
    /// The developer's probe line is due, and the last one logged (logged again only when it
    /// changed).
    census_due: bool,
    census: String,
}

impl Textures {
    /// Whether the textures are still on their way into the game.
    pub fn pending(&self) -> bool {
        self.building > 0
            || (self.wanted()
                && matches!(
                    self.progress,
                    None | Some(Progress::Working | Progress::Waiting | Progress::Write(_))
                ))
    }

    /// Whether the game must restart for the rest of them.
    pub fn restart(&self) -> bool {
        self.progress == Some(Progress::Restart)
    }

    /// Why the game refused them, if it did.
    pub fn refused(&self) -> Option<&'static str> {
        match self.progress {
            Some(Progress::Refused(why)) => Some(why),
            _ => None,
        }
    }

    pub fn wanted(&self) -> bool {
        !self.stores.is_empty() || !self.bindings.is_empty() || self.alias.is_some()
    }

    /// The names to bind: the server's map first (by its keys), then each streamed texture by
    /// its own name.
    fn bind(&mut self) {
        let content_of = |name: &str| {
            self.files
                .iter()
                .find(|(stem, ..)| stem == name)
                .map(|(_, hash, ..)| build::content_key(hash))
        };
        let mut bindings: Vec<Binding> = self
            .map
            .iter()
            .filter_map(|entry| {
                let content = content_of(&entry.texture)?;
                Some(Binding {
                    name: entry.original,
                    content,
                    listed: true,
                })
            })
            .collect();
        bindings.extend(self.files.iter().map(|(stem, hash, _, replace)| Binding {
            name: romevi_natives::texture_key(stem),
            content: build::content_key(hash),
            listed: *replace,
        }));
        if bindings != self.bindings {
            self.bindings = bindings;
            self.dirty = true;
        }
    }
}

/// The texture thread's work.
enum Job {
    /// Build a store of the sources not in a store of this run yet.
    Store(PathBuf, String, Vec<build::Source>),
    /// Write the alias table of these pairs.
    Alias(PathBuf, String, Vec<(u64, u64)>),
}

/// The texture thread, started at the first job; it lives as long as the game.
fn send(job: Job) {
    static THREAD: OnceLock<Option<mpsc::Sender<Job>>> = OnceLock::new();
    let sender = THREAD.get_or_init(|| {
        let (send, jobs) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("romevi-textures".into())
            .spawn(move || run(&jobs));
        match started {
            Ok(_) => Some(send),
            Err(error) => {
                tracing::warn!("textures: the texture thread: {error}");
                None
            }
        }
    });
    // Counted before it is sent, so the thread's count down never comes first.
    if let Some(shared) = shared::lock().as_mut() {
        shared.textures.building += 1;
    }
    let sent = sender
        .as_ref()
        .is_some_and(|sender| sender.send(job).is_ok());
    if !sent && let Some(shared) = shared::lock().as_mut() {
        shared.textures.building = shared.textures.building.saturating_sub(1);
    }
}

/// The texture thread: each job in turn, its result handed to the main thread.
fn run(jobs: &mpsc::Receiver<Job>) {
    let mut tried: BTreeSet<String> = BTreeSet::new();
    while let Ok(job) = jobs.recv() {
        let done = match job {
            Job::Store(host, game, sources) => {
                let new: Vec<build::Source> = sources
                    .into_iter()
                    .filter(|source| tried.insert(source.hash.clone()))
                    .collect();
                store(&host, &game, &new)
            }
            Job::Alias(host, game, pairs) => alias(&host, &game, pairs),
        };
        if let Some(shared) = shared::lock().as_mut() {
            let textures = &mut shared.textures;
            textures.building = textures.building.saturating_sub(1);
            match done {
                Some(Done::Store(store)) => textures.stores.push(store),
                Some(Done::Alias(file)) => textures.alias = Some(file),
                None => {}
            }
            textures.dirty = true;
        }
    }
}

/// What a job made.
enum Done {
    Store(StoreFile),
    Alias(AliasFile),
}

fn store(host: &std::path::Path, game: &str, sources: &[build::Source]) -> Option<Done> {
    if sources.is_empty() {
        return None;
    }
    match build::store(host, sources) {
        Ok(Some(written)) => {
            tracing::info!(
                "textures: built {} ({} textures)",
                written.file,
                written.keys.len()
            );
            Some(Done::Store(StoreFile {
                path: format!("{game}{}", written.file),
                keys: written.keys,
            }))
        }
        Ok(None) => None,
        Err(error) => {
            tracing::warn!("textures: writing a texture store: {error}");
            None
        }
    }
}

fn alias(host: &std::path::Path, game: &str, pairs: Vec<(u64, u64)>) -> Option<Done> {
    match build::alias_table(host, &pairs) {
        Ok(file) => Some(Done::Alias(AliasFile {
            path: format!("{game}{file}"),
            pairs,
        })),
        Err(error) => {
            tracing::warn!("textures: writing an alias table: {error}");
            None
        }
    }
}

/// Of the files placed, the ones the game registers: the streamed textures (for the texture
/// stores), then the rest (for the game's streamer).
pub(super) fn split(placed: Vec<Placed>) -> (Vec<Placed>, Vec<Placed>) {
    placed
        .into_iter()
        .filter(|placed| placed.registers)
        .partition(|placed| {
            placed.kind == romevi_session::assets::Kind::Texture
                && placed.key.starts_with(KEY_PREFIX)
        })
}

/// The session thread placed `placed` (every file the server streams now) under `mount`.
pub fn placed(mount: &Mount, placed: &[Placed]) {
    let files: Vec<(String, String, PathBuf, bool)> = placed
        .iter()
        .filter_map(|placed| {
            let stem = placed.key.strip_prefix(KEY_PREFIX)?;
            Some((
                stem.to_ascii_lowercase(),
                placed.hash.clone(),
                placed.host.clone(),
                placed.replace,
            ))
        })
        .collect();
    let folder = (
        mount.host.join(build::STORES),
        format!("{}{}\\", mount.game, build::STORES),
    );
    let sources: Vec<build::Source> = files
        .iter()
        .map(|(_, hash, host, _)| build::Source {
            hash: hash.clone(),
            host: host.clone(),
        })
        .collect();
    {
        let mut guard = shared::lock();
        let Some(shared) = guard.as_mut() else {
            return;
        };
        shared.textures.folder = Some(folder.clone());
        shared.textures.files = files;
        shared.textures.bind();
    }
    if !sources.is_empty() {
        send(Job::Store(folder.0, folder.1, sources));
    }
}

/// The server's replacement map came (the whole of it).
pub fn map(entries: &[TextureReplacement]) {
    if let Some(shared) = shared::lock().as_mut() {
        shared.textures.map = entries.to_vec();
        shared.textures.census_due = true;
        shared.textures.bind();
    }
}

/// One step of the game's side, when something changed or a second passed.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn tick(image: &Image) {
    let mut guard = shared::lock();
    let Some(shared) = guard.as_mut() else {
        return;
    };
    let textures = &mut shared.textures;
    if textures.census_due && super::place::tried("dds") {
        let census = texture_store::live::census(image);
        if census != textures.census {
            tracing::info!("textures: {census}");
            textures.census = census;
        }
    }
    textures.census_due = false;
    let watch = textures
        .watched
        .is_none_or(|at| at.elapsed() >= WATCH_EVERY);
    if !textures.wanted() || (!textures.dirty && !watch) {
        return;
    }
    if watch {
        textures.watched = Some(Instant::now());
    }
    let wanted = Wanted {
        stores: &textures.stores,
        bindings: &textures.bindings,
        alias: textures.alias.as_ref(),
    };
    // SAFETY: the caller's promise.
    let progress = unsafe { texture_store::step(image, &mut textures.routes, &wanted, watch) };
    textures.dirty = progress == Progress::Working;
    if let Progress::Write(pairs) = &progress
        && textures.asked.as_ref() != Some(pairs)
        && let Some((host, game)) = textures.folder.clone()
    {
        textures.asked = Some(pairs.clone());
        drop(guard);
        send(Job::Alias(host, game, pairs.clone()));
        guard = shared::lock();
    }
    if let Some(shared) = guard.as_mut() {
        let textures = &mut shared.textures;
        if textures.progress.as_ref() != Some(&progress) {
            tracing::debug!("textures: {progress:?}");
            textures.census_due = progress != Progress::Waiting;
        }
        textures.progress = Some(progress);
    }
}

#[cfg(test)]
mod tests;
