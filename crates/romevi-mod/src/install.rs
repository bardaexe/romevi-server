// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bringing a version into ROME VI's home from the portal's feed ([`crate::feed`]): the package goes
//! into `versions\downloading`, is checked whole against the signed manifest, unpacked and checked
//! file by file there, and moved to `versions\<version>` in one step. A game closed in the middle
//! leaves a part that the next start goes on with, as long as the portal still offers that version.
//!
//! One program of ROME VI does this at a time (`update.lock`, the launcher's too).

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use crate::feed::{self, Offer, Source, Why};
use crate::installed::{self, MANIFEST};
use crate::manifest::Release;
use crate::package::{Listed, checked, inside};
use crate::versions::{self, VERSIONS};
use crate::{fetch, unpack};

/// Where a version is made. No version has this name.
const MAKING: &str = "downloading";
/// In it: the manifest the part belongs to, the part, and a broken version moved out of the way.
const OFFERED: &str = "offered.jws";
const PART: &str = "package.part";
const BROKEN: &str = "broken";
/// The file whoever brings a version holds open, sharing it with nobody.
const TURN: &str = "update.lock";
/// The channel of a version made on this PC, which follows no feed.
const LOCAL: &str = "local";
/// A folder just written may be held by a virus scanner for a moment: how often the move is tried.
const MOVES: u32 = 20;
const MOVE_AGAIN: Duration = Duration::from_millis(250);

/// What came of it.
#[derive(Debug, PartialEq, Eq)]
pub enum Brought {
    /// The version was laid, for the next start.
    Version(String),
    /// The portal has none, or none newer than what is here.
    Nothing(&'static str),
    /// Another program of ROME VI is at it.
    Another,
}

/// How far it is, for the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Downloading { done: u64, size: u64 },
    Unpacking,
}

/// The free bytes of the disk a folder is on, when that is known.
pub type Room<'a> = &'a dyn Fn(&Path) -> Option<u64>;

/// The turn to change the home, given back when it is dropped.
struct Turn(#[expect(dead_code, reason = "held open, never read")] File);

impl Turn {
    fn take(home: &Path) -> Option<Self> {
        let mut options = File::options();
        options.write(true).create(true).truncate(false);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        options.open(home.join(TURN)).ok().map(Self)
    }
}

/// Lay the portal's version in `home` when it is newer than every one there, or is the newest one there
/// and that is broken. `tell` hears how far it is.
pub fn bring(
    home: &Path,
    keys: &[&str],
    source: &dyn Source,
    room: Room,
    tell: &dyn Fn(Step),
) -> Result<Brought, Why> {
    std::fs::create_dir_all(home.join(VERSIONS))?;
    let Some(_turn) = Turn::take(home) else {
        return Ok(Brought::Another);
    };
    let Some(answer) = source.newest()? else {
        return Ok(Brought::Nothing("the portal offers no version yet"));
    };
    let offer = feed::offer(&answer, keys)?;
    if let Some(why) = unwanted(home, keys, &offer) {
        return Ok(Brought::Nothing(why));
    }
    let making = home.join(VERSIONS).join(MAKING);
    prepare(&making, &offer)?;
    let laid = lay(home, &making, &offer, source, room, tell);
    // A part is worth keeping only when the connection failed.
    if !laid.as_ref().is_err_and(Why::may_pass) {
        let _ = std::fs::remove_dir_all(&making);
    }
    laid.map(|()| Brought::Version(offer.release.version))
}

fn lay(
    home: &Path,
    making: &Path,
    offer: &Offer,
    source: &dyn Source,
    room: Room,
    tell: &dyn Fn(Step),
) -> Result<(), Why> {
    let release = &offer.release;
    let folder = versions::folder_of(home, &release.version)
        .ok_or(Why::NotSigned("its version is no version's name"))?;
    let (part, made) = (making.join(PART), making.join(&release.version));
    fetch::package(&part, offer, source, room, tell)?;
    tell(Step::Unpacking);
    unpack::package(&part, release, &made, room)?;
    std::fs::write(made.join(MANIFEST), &offer.text)?;
    place(&made, &folder, release, &making.join(BROKEN))
}

/// Remove what an ended download left, when nobody is at one.
pub fn tidy(home: &Path) {
    let making = home.join(VERSIONS).join(MAKING);
    if making.is_dir()
        && let Some(_turn) = Turn::take(home)
    {
        let _ = std::fs::remove_dir_all(making);
    }
}

/// Why `offer` is not taken, by the newest version here whose manifest is signed, whole or not: never an
/// older one, and nothing where that one is whole.
fn unwanted(home: &Path, keys: &[&str], offer: &Offer) -> Option<&'static str> {
    let mut signed = versions::versions(home)
        .into_iter()
        .filter_map(|(at, folder)| {
            let release = installed::signed(&folder, at.text(), keys).ok()?;
            Some((at, folder, release))
        });
    let (version, folder, release) = signed.next()?;
    if release.channel == LOCAL {
        return Some("the version here was made on this PC");
    }
    if version > offer.version {
        return Some("the portal's version is older than the one here");
    }
    let whole = || {
        wrong(&folder, &release.files).is_empty()
            && installed::strange(&folder, &release.files).is_none_or(|strange| strange.is_empty())
    };
    (version == offer.version && whole()).then_some("the newest version is here already")
}

/// The files that are missing in `folder` or not as signed.
fn wrong<'a>(folder: &Path, files: &'a [Listed]) -> Vec<&'a Listed> {
    let right = |file: &Listed| {
        inside(folder, &file.path).is_some_and(|path| checked(&path, &file.sha256).is_some())
    };
    files.iter().filter(|file| !right(file)).collect()
}

/// The folder a version is made in, with the part of an earlier start when it is of this very offer.
fn prepare(making: &Path, offer: &Offer) -> Result<(), Why> {
    let offered = making.join(OFFERED);
    if std::fs::read_to_string(&offered).is_ok_and(|text| text == offer.text) {
        return Ok(());
    }
    if making.exists() {
        std::fs::remove_dir_all(making)?;
    }
    std::fs::create_dir_all(making)?;
    Ok(std::fs::write(offered, &offer.text)?)
}

/// Move the finished version among the others in one step. A broken one of the same version is moved
/// to `broken` first; one a game runs from cannot be, and gets its wrong files back one by one.
fn place(made: &Path, folder: &Path, release: &Release, broken: &Path) -> Result<(), Why> {
    if !folder.exists() {
        return moved(made, folder);
    }
    if broken.exists() {
        std::fs::remove_dir_all(broken)?;
    }
    if std::fs::rename(folder, broken).is_err() {
        return mend(made, folder, release);
    }
    moved(made, folder).inspect_err(|_| {
        let _ = std::fs::rename(broken, folder);
    })
}

fn moved(from: &Path, to: &Path) -> Result<(), Why> {
    for _ in 1..MOVES {
        if std::fs::rename(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(MOVE_AGAIN);
    }
    Ok(std::fs::rename(from, to)?)
}

/// Put back what is wrong of the version in `folder` from the whole one in `made`, its manifest last.
fn mend(made: &Path, folder: &Path, release: &Release) -> Result<(), Why> {
    for path in installed::strange(folder, &release.files).unwrap_or_default() {
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else {
            std::fs::remove_file(path)?;
        }
    }
    for file in wrong(folder, &release.files) {
        let paths = inside(made, &file.path).zip(inside(folder, &file.path));
        let (from, to) = paths.ok_or(Why::NotSigned("its manifest names a file outside it"))?;
        std::fs::create_dir_all(to.parent().unwrap_or(folder))?;
        std::fs::rename(from, to)?;
    }
    Ok(std::fs::rename(made.join(MANIFEST), folder.join(MANIFEST))?)
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
