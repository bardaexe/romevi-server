// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The backups of a server: making them, the folder they are in, and which one the next start
//! puts back.

use super::{
    Backup, Kind, Live, Outcome, Places, Running, State,
    archive::{Archive, Writing, plain},
    local, now, private, remote, restore, room, settings, size,
};
use crate::config::shown;
use crate::store::database::{Kind as DatabaseKind, Options};
use anyhow::{Context, bail, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

const ENDING: &str = ".zip";
/// What the name of a backup under way ends in, and of its folder for copies.
const PART: &str = ".part";
const SCRATCH: &str = ".copies";

/// The backups of a server.
pub struct Backups {
    folder: PathBuf,
    pub(super) places: Places,
    pub(super) database: Options,
    pub(super) live: Live,
    keep: AtomicUsize,
    reserve: AtomicU64,
    state: Mutex<State>,
}

impl Backups {
    /// The backups in `folder` (made with the first one) of the files at `places` and the
    /// tables in `database`. What a stopped backup left behind is removed.
    pub fn new(folder: PathBuf, places: Places, database: Options, live: Live) -> Arc<Self> {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let left = [PART, SCRATCH]
                .iter()
                .find_map(|end| name.strip_suffix(end));
            if left.is_some_and(is_name) {
                let _ = local::remove_any(&entry.path());
            }
        }
        let restore = restore::noted(&places);
        Arc::new(Self {
            folder,
            places,
            database,
            live,
            keep: AtomicUsize::new(settings::DEFAULT_KEEP as usize),
            reserve: AtomicU64::new(room::RESERVE),
            state: Mutex::new(State {
                restore,
                ..State::default()
            }),
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// How many scheduled backups are kept, and how many made before a restore.
    pub fn set_keep(&self, count: usize) {
        self.keep.store(count.max(1), Ordering::Release);
    }

    /// How many bytes stay free on the disks backups are written to and restored on.
    pub(super) fn reserve(&self) -> u64 {
        self.reserve.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(super) fn set_reserve(&self, bytes: u64) {
        self.reserve.store(bytes, Ordering::Release);
    }

    pub(super) fn now(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What goes on.
    pub fn state(&self) -> State {
        self.now().clone()
    }

    /// Tells [`Backups::state`] when the next backup by the clock is due.
    pub(crate) fn set_next(&self, next: Option<u64>) {
        self.now().next = next;
    }

    /// Every whole backup, the latest first.
    pub fn list(&self) -> anyhow::Result<Vec<Backup>> {
        let entries = match std::fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).with_context(|| shown(&self.folder)),
        };
        let mut list = Vec::new();
        for entry in entries {
            let entry = entry?;
            let file = entry.file_name();
            let name = file.to_str().and_then(|name| name.strip_suffix(ENDING));
            let Some(name) = name.filter(|name| is_name(name)) else {
                continue;
            };
            match self.opened(name) {
                Ok(archive) => list.push(archive.backup),
                Err(error) => debug!("server", "backup {name}: {error:#}"),
            }
        }
        list.sort_by(|a, b| (b.made, &b.name).cmp(&(a.made, &a.name)));
        Ok(list)
    }

    /// The file of a backup, which is there.
    pub fn path(&self, name: &str) -> anyhow::Result<PathBuf> {
        let name = name.strip_suffix(ENDING).unwrap_or(name);
        let path = self.folder.join(format!("{name}{ENDING}"));
        ensure!(is_name(name) && path.is_file(), "there is no backup {name}");
        Ok(path)
    }

    /// A backup opened; its name is the file's, whatever was written in it.
    pub(super) fn opened(&self, name: &str) -> anyhow::Result<Archive> {
        let mut archive = Archive::open(&self.path(name)?)?;
        name.strip_suffix(ENDING)
            .unwrap_or(name)
            .clone_into(&mut archive.backup.name);
        Ok(archive)
    }

    /// Reads a backup from its first byte to its last and says whether it is whole.
    pub fn check(&self, name: &str) -> anyhow::Result<Backup> {
        let mut archive = self.opened(name)?;
        archive.check()?;
        Ok(archive.backup)
    }

    pub fn remove(&self, name: &str) -> anyhow::Result<()> {
        let path = self.path(name)?;
        let name = name.strip_suffix(ENDING).unwrap_or(name);
        {
            let state = self.now();
            let read = state.reading.as_ref().map(|reading| reading.name.as_str());
            if [read, state.restore.as_deref()].contains(&Some(name)) {
                bail!(
                    "the next start puts this backup back, or it is being read; cancel that first"
                );
            }
        }
        std::fs::remove_file(&path).with_context(|| path.display().to_string())
    }

    /// Begins a backup on a thread of its own; an error when one is being made already. How it
    /// went is in [`Backups::state`] and in the log.
    pub fn start(self: &Arc<Self>, kind: Kind, note: &str) -> anyhow::Result<()> {
        self.begin(kind)?;
        let (this, note) = (Arc::clone(self), note.to_owned());
        let spawned = std::thread::Builder::new()
            .name("romevi-backup".into())
            .spawn(move || {
                let _ = this.make(kind, &note);
            });
        if let Err(error) = spawned {
            self.now().running = None;
            return Err(error).context("starting the backup");
        }
        Ok(())
    }

    /// Makes a backup while the caller waits.
    pub fn make_now(&self, kind: Kind, note: &str) -> anyhow::Result<Backup> {
        self.begin(kind)?;
        self.make(kind, note)
    }

    fn begin(&self, kind: Kind) -> anyhow::Result<()> {
        let mut state = self.now();
        if state.running.is_some() {
            bail!("a backup is being made already");
        }
        state.running = Some(Running {
            kind,
            began: now(),
            step: "starting",
        });
        Ok(())
    }

    fn step(&self, step: &'static str) {
        if let Some(running) = &mut self.now().running {
            running.step = step;
        }
    }

    /// The backup [`Backups::begin`] announced.
    fn make(&self, kind: Kind, note: &str) -> anyhow::Result<Backup> {
        // A mistake of ours in it must not leave it "under way" for good.
        let write = std::panic::AssertUnwindSafe(|| self.write(kind, note));
        let made = std::panic::catch_unwind(write)
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the server failed on it")));
        let mut state = self.now();
        state.running = None;
        state.last = Some(Outcome {
            at: now(),
            name: made.as_ref().ok().map(|backup| backup.name.clone()),
            error: made.as_ref().err().map(|error| format!("{error:#}")),
        });
        drop(state);
        match &made {
            Ok(backup) => {
                info!(
                    "server",
                    "backup {} made: {}, {} tables with {} rows",
                    backup.name,
                    size(backup.bytes),
                    backup.tables,
                    backup.rows
                );
                for what in &backup.left_out {
                    debug!("server", "not in the backup: {what}");
                }
                self.prune(kind, &backup.name);
            }
            Err(error) => error!("server", "no backup was made: {error:#}"),
        }
        made
    }

    fn write(&self, kind: Kind, note: &str) -> anyhow::Result<Backup> {
        // Those before give the best guess at the size of the next. Writing it looks again.
        let last = self.list()?.first().map_or(0, |backup| backup.bytes);
        let needed = last.saturating_add(self.places.largest());
        room::ensure(&self.folder, needed, self.reserve())?;
        room::memory(self.places.memory())?;
        private::folder(&self.folder).with_context(|| format!("making {}", shown(&self.folder)))?;
        let made = now();
        let name = self.free_name(kind);
        let part = self.folder.join(format!("{name}{PART}"));
        let scratch = self.folder.join(format!("{name}{SCRATCH}"));
        private::folder(&scratch)?;
        let done = self.write_to(&part, &scratch, (&name, made, kind, note));
        let _ = local::remove_any(&scratch);
        let path = self.folder.join(format!("{name}{ENDING}"));
        let done = done.and_then(|backup| {
            std::fs::rename(&part, &path)?;
            Ok(Backup {
                bytes: std::fs::metadata(&path)?.len(),
                ..backup
            })
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        done
    }

    fn write_to(
        &self,
        part: &Path,
        scratch: &Path,
        (name, made, kind, note): (&str, u64, Kind, &str),
    ) -> anyhow::Result<Backup> {
        let mut out = Writing::new(part, self.reserve())?;
        self.step("the server's files");
        let mut left_out = Vec::new();
        // What is there may be damaged, which is why a backup is put in its place.
        let damaged = (kind == Kind::BeforeRestore).then_some(&mut left_out);
        let mut counted = local::save((&self.places, &self.live), scratch, &mut out, damaged)?;
        if self.database.kind != DatabaseKind::Sqlite {
            self.step("the database");
            counted = remote::save(&self.database, &mut out, &mut left_out)?;
        }
        self.step("finishing");
        let backup = Backup {
            name: name.to_owned(),
            made,
            kind,
            note: plain(note),
            bytes: 0,
            server_build: env!("CARGO_PKG_VERSION").to_owned(),
            database: self.database.kind.word().to_owned(),
            tables: counted.0,
            rows: counted.1,
            left_out,
        };
        out.finish(backup.clone())?;
        // Read back from the disk: a backup nobody can read is none.
        let mut written = Archive::open(part)?;
        written.check().context("reading the backup back")?;
        Ok(backup)
    }

    /// A name by the clock that no backup has.
    fn free_name(&self, kind: Kind) -> String {
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
        let name = format!("{time}_{}", kind.word());
        let mut free = name.clone();
        let mut count = 1;
        while self.folder.join(format!("{free}{ENDING}")).exists() {
            count += 1;
            free = format!("{name}-{count}");
        }
        free
    }

    /// Removes the oldest of `kind` over the number kept; never one that somebody asked for,
    /// the one just `made`, or the one the next start puts back.
    fn prune(&self, kind: Kind, made: &str) {
        if kind == Kind::Manual {
            return;
        }
        let Ok(list) = self.list() else { return };
        let awaited = self.now().restore.clone();
        let old = list
            .iter()
            .filter(|backup| backup.kind == kind)
            .skip(self.keep.load(Ordering::Acquire))
            .filter(|backup| backup.name != made && Some(&backup.name) != awaited.as_ref());
        for backup in old {
            match self.remove(&backup.name) {
                Ok(()) => debug!("server", "the old backup {} was removed", backup.name),
                Err(error) => warn!("server", "the old backup {}: {error:#}", backup.name),
            }
        }
    }

    /// Has the next start put a backup back, which is checked now.
    pub fn restore_at_next_start(&self, name: &str) -> anyhow::Result<()> {
        let backup = self.check(name)?;
        self.fits(&backup)?;
        restore::note(&self.places, &backup.name)?;
        self.now().restore = Some(backup.name);
        Ok(())
    }

    /// Takes that back; whether there was one.
    pub fn cancel_restore(&self) -> anyhow::Result<bool> {
        let mut state = self.now();
        restore::forget(&self.places)?;
        let reading = state.reading.as_mut();
        let awaited = reading.is_some_and(|reading| std::mem::take(&mut reading.restore));
        Ok(state.restore.take().is_some() || awaited)
    }

    /// Whether a backup's tables go into the database the settings name.
    pub(super) fn fits(&self, backup: &Backup) -> anyhow::Result<()> {
        let ours = self.database.kind.word();
        ensure!(
            backup.database == ours,
            "the backup's tables are from {}, and [database] in server.toml says {ours}: set type to what it was, restore, and move the tables afterwards",
            backup.database
        );
        Ok(())
    }
}

/// Whether `name` can be a backup's: nothing in it leads out of the folder.
fn is_name(name: &str) -> bool {
    const MOST: usize = 100;
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (1..=MOST).contains(&name.len()) && name.bytes().all(plain)
}
