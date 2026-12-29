// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portraits kept on this PC, so that the same person is not photographed again at the next start:
//! `<home>/portraits/<server>/<portrait>.png`. A portrait's name is a hash of all that makes it (the look,
//! the game's build, the server's clothes, how the studio is set up), so an outdated one is never found.
//! Each server has a folder of its own, named by a hash: no server's scripts can find out, by how soon a
//! portrait is there, whom another server shows. Nothing in a name or a file says who a player is.
//!
//! The files are read and written on a thread of their own. What is read is not trusted: its size, its
//! format and what it shows are checked as if it came from anywhere. Whatever goes wrong only means that
//! the portrait is made again.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use romevi_game::ui::portraits::Portrait;
use romevi_session::Look;

/// The folder under ROME VI's home.
const FOLDER: &str = "portraits";
/// Raise it when a portrait of the same look is to look different: its framing, pose, light, size, or what
/// counts as a good one.
const STUDIO_VERSION: u32 = 1;
const PICTURE: &str = "png";
/// How a picture is stored, part of its name: another format never finds this one's files.
const FORMAT: &[u8] = b"png, rgba, 8 bits";
/// What a picture is called while it is written.
const PARTIAL: &str = "part";
/// The hex digits of a hash that name a folder or a picture.
const NAME_DIGITS: usize = 40;
/// The largest picture that is read or kept, in bytes: twice what the largest portrait has uncompressed.
const MOST_OF_PICTURE: u64 = 512 * 1024;
/// How much is kept: pictures of one server, and bytes of all together. The ones used longest ago go first.
const LIMITS: Limits = Limits {
    of_server: 256,
    bytes: 128 * 1024 * 1024,
};

#[derive(Clone, Copy)]
struct Limits {
    of_server: usize,
    bytes: u64,
}

/// Where a portrait is kept: its server's folder and its name there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    server: String,
    picture: String,
}

impl Place {
    /// For `look` on the server known by `server`, wearing `clothes` of the server's files, photographed as
    /// `studio` says.
    pub(super) fn new(server: &str, clothes: &[u8; 32], studio: &[u32], look: &Look) -> Self {
        let mut all = blake3::Hasher::new();
        all.update(&romevi_game::image::SUPPORTED_BLAKE3);
        all.update(clothes);
        all.update(FORMAT);
        // Each list after its length, so two different ones never read the same.
        let mut words = |list: &[u32]| {
            all.update(&(list.len() as u64).to_le_bytes());
            for word in list {
                all.update(&word.to_le_bytes());
            }
        };
        words(&[STUDIO_VERSION]);
        words(studio);
        words(&look.pieces);
        let colours: Vec<u32> = look.variants.iter().flat_map(|&(p, c)| [p, c]).collect();
        words(&colours);
        all.update(&look.model.to_le_bytes());
        all.update(&look.height.to_le_bytes());
        Self {
            server: name(&blake3::hash(server.as_bytes())),
            picture: name(&all.finalize()),
        }
    }

    fn file(&self, root: &Path) -> PathBuf {
        root.join(&self.server)
            .join(&self.picture)
            .with_extension(PICTURE)
    }
}

fn name(hash: &blake3::Hash) -> String {
    hash.to_hex()[..NAME_DIGITS].to_owned()
}

enum Work {
    Find(Place),
    Keep(Place, Portrait),
}

/// The album's thread, as the game's frame reaches it.
pub(super) struct Album {
    work: Option<Sender<Work>>,
    found: Receiver<(Place, Option<Portrait>)>,
}

impl Default for Album {
    fn default() -> Self {
        let home = crate::platform::settings::home();
        Self::open(home.map(|home| home.join(FOLDER)))
    }
}

impl Album {
    /// The album in the folder `root`; without one, or without a thread, it finds and keeps nothing.
    fn open(root: Option<PathBuf>) -> Self {
        let (work, orders) = mpsc::channel();
        let (tell, found) = mpsc::channel();
        let started = root.and_then(|root| {
            std::thread::Builder::new()
                .name("romevi-portraits".into())
                .spawn(move || run(&root, &orders, &tell))
                .ok()
        });
        Self {
            work: started.map(|_| work),
            found,
        }
    }

    /// Look for the portrait at `place`: [`Self::take`] gives the answer. False when there is no album.
    pub(super) fn find(&self, place: Place) -> bool {
        self.send(Work::Find(place))
    }

    pub(super) fn keep(&self, place: Place, portrait: Portrait) {
        self.send(Work::Keep(place, portrait));
    }

    fn send(&self, work: Work) -> bool {
        self.work.as_ref().is_some_and(|to| to.send(work).is_ok())
    }

    /// The next answer: the portrait looked for, or none when it is not there.
    pub(super) fn take(&self) -> Option<(Place, Option<Portrait>)> {
        self.found.try_recv().ok()
    }
}

/// The thread: one order after the other. After the last one waiting that kept something, what is too much
/// goes.
fn run(root: &Path, orders: &Receiver<Work>, tell: &Sender<(Place, Option<Portrait>)>) {
    trim(root, LIMITS);
    let mut kept = false;
    loop {
        let order = match orders.try_recv() {
            Ok(order) => order,
            Err(_) => {
                if std::mem::take(&mut kept) {
                    trim(root, LIMITS);
                }
                let Ok(order) = orders.recv() else {
                    return;
                };
                order
            }
        };
        match order {
            Work::Find(place) => {
                let portrait = find(root, &place);
                if tell.send((place, portrait)).is_err() {
                    return;
                }
            }
            Work::Keep(place, portrait) => match keep(root, &place, &portrait) {
                Ok(()) => kept = true,
                Err(why) => tracing::warn!("switcher: a portrait is not kept on the disk: {why}"),
            },
        }
    }
}

/// The portrait at `place`, used now. A file that is no portrait goes.
fn find(root: &Path, place: &Place) -> Option<Portrait> {
    let path = place.file(root);
    if !fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let portrait = read(&path);
    match &portrait {
        Ok(_) => {
            // The date says when it was used last; without it the picture only goes sooner.
            let file = fs::File::options().write(true).open(&path);
            let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
        }
        Err(why) => {
            tracing::info!("switcher: a kept portrait is of no use and is made again: {why}");
            let _ = fs::remove_file(&path);
        }
    }
    portrait.ok()
}

fn read(path: &Path) -> Result<Portrait, String> {
    let mut bytes = Vec::new();
    // One byte more than allowed is enough to know, however large the file is.
    fs::File::open(path)
        .and_then(|file| file.take(MOST_OF_PICTURE + 1).read_to_end(&mut bytes))
        .map_err(|why| why.to_string())?;
    if bytes.len() as u64 > MOST_OF_PICTURE {
        return Err("it is too large".into());
    }
    let (width, height, pixels) = romevi_game::phone::decode_picture(&bytes)?;
    Portrait::checked(width, height, pixels)
}

/// Written under another name first, so a picture is there whole or not at all.
fn keep(root: &Path, place: &Place, portrait: &Portrait) -> io::Result<()> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, portrait.width, portrait.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&portrait.pixels))
        .map_err(io::Error::other)?;
    let path = place.file(root);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Another game of this PC may keep the same one now.
    let partial = path.with_extension(format!("{}.{PARTIAL}", std::process::id()));
    let written = fs::write(&partial, &bytes).and_then(|()| fs::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

/// A kept file: when it was used last, its bytes, and where it is.
struct Kept {
    used: SystemTime,
    bytes: u64,
    path: PathBuf,
}

/// The files directly in `folder`.
fn files(folder: &Path) -> Vec<Kept> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let about = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            Some(Kept {
                used: about.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                bytes: about.len(),
                path: entry.path(),
            })
        })
        .collect()
}

/// Deletes what is more than `limits` let stay, those used longest ago first, and folders left empty.
fn trim(root: &Path, limits: Limits) {
    let mut all = Vec::new();
    for folder in fs::read_dir(root).into_iter().flatten().flatten() {
        if !folder.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let mut own = files(&folder.path());
        own.sort_by_key(|kept| std::cmp::Reverse(kept.used));
        for old in own.drain(limits.of_server.min(own.len())..) {
            let _ = fs::remove_file(old.path);
        }
        // Only an empty folder can be removed this way.
        let _ = fs::remove_dir(folder.path());
        all.append(&mut own);
    }
    all.sort_by_key(|kept| std::cmp::Reverse(kept.used));
    let mut bytes = 0;
    for kept in all {
        bytes += kept.bytes;
        if bytes > limits.bytes {
            let _ = fs::remove_file(kept.path);
        }
    }
}

#[cfg(test)]
#[path = "album_tests.rs"]
mod tests;
