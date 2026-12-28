// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A staged build put in place when the server starts, and the program run again.
//!
//! Only the program and the files that ship with it (its license texts, the starter examples,
//! the package's notes) are replaced; what they replace moves to `updates/previous`, so a step
//! that fails puts everything back. The rest of the package (its example resources, the
//! assistant skills) stays in `updates/package` for the owner to copy. The `.toml` files the
//! owner wrote, `resources` and `db` are never touched.
use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use serde_json::Value;

use super::program_name;
use super::stage::{MARKER, STAGED, remove};

/// Where the files a build replaced are kept, until the next build replaces them.
const PREVIOUS: &str = "previous";
/// Where the rest of the newest package stays.
const PACKAGE: &str = "package";
/// The package's files beside the program that a new build replaces, besides the program.
const REPLACED: [&str; 11] = [
    "LICENSE",
    "NOTICE.md",
    "ADDITIONAL-TERMS.md",
    "THIRD-PARTY-LICENSES.txt",
    "LICENSES",
    "README.md",
    "server.example.toml",
    "permissions.example.toml",
    "secrets.example.toml",
    "relay.example.toml",
    "manifest.json",
];
/// Held by a server that restarts on Windows until it has exited; the new one waits for it.
const RESTART_LOCK: &str = "restart.lock";

/// Puts the build staged in `folder` in place of `program` and the files beside it. Returns its
/// number when it did; nothing when no build is staged, or the staged one is not newer than
/// `this_build` (it is removed).
pub fn apply_staged(
    folder: &Path,
    program: &Path,
    this_build: Option<u64>,
) -> anyhow::Result<Option<u64>> {
    let staged = folder.join(STAGED);
    if !staged.is_dir() {
        return Ok(None);
    }
    let marker = fs::read(staged.join(MARKER))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let build = marker.as_ref().and_then(|m| m.get("build")?.as_u64());
    let platform = marker.as_ref().and_then(|m| m.get("platform")?.as_str());
    let (Some(build), Some(platform)) = (build, platform) else {
        remove(&staged)?;
        bail!("the staged build was incomplete and is removed");
    };
    if this_build.is_some_and(|this| build <= this) {
        remove(&staged)?;
        return Ok(None);
    }
    let directory = program.parent().context("the program's folder")?;
    let program_file = program.file_name().context("the program's name")?;
    let previous = folder.join(PREVIOUS);
    remove(&previous)?;
    fs::create_dir_all(&previous)?;
    let mut pairs = vec![(
        staged.join(program_name(platform)),
        PathBuf::from(program_file),
    )];
    pairs.extend(
        REPLACED
            .iter()
            .map(|name| (staged.join(name), PathBuf::from(name))),
    );
    let mut moved = Vec::new();
    if let Err(error) = replace(&pairs, directory, &previous, &mut moved) {
        undo(&moved);
        return Err(error.context("putting the new build in place; the old one stays"));
    }
    let package = folder.join(PACKAGE);
    remove(&package)?;
    fs::rename(&staged, &package)?;
    Ok(Some(build))
}

/// Moves each staged file of `pairs` to its name in `directory`, the file it replaces first to
/// `previous`. Every move done is added to `moved`, so it can be undone.
fn replace(
    pairs: &[(PathBuf, PathBuf)],
    directory: &Path,
    previous: &Path,
    moved: &mut Vec<(PathBuf, PathBuf)>,
) -> anyhow::Result<()> {
    for (index, (from, name)) in pairs.iter().enumerate() {
        if !from.exists() {
            if index == 0 {
                bail!("the staged build has no program");
            }
            continue;
        }
        let to = directory.join(name);
        // On the disk before anything is replaced: a power cut right after would else leave the
        // name of the new file with nothing in it.
        flush(from).with_context(|| format!("writing {}", from.display()))?;
        if to.exists() {
            let kept = previous.join(name);
            set_aside(&to, &kept).with_context(|| format!("moving {}", to.display()))?;
            moved.push((to.clone(), kept));
        }
        fs::rename(from, &to).with_context(|| format!("putting {} in place", to.display()))?;
        moved.push((from.clone(), to));
    }
    Ok(())
}

/// Waits until a file's bytes are on the disk; nothing for a folder.
fn flush(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    fs::File::options().write(true).open(path)?.sync_all()
}

/// Keeps what is at `at` as `kept`. A file stays in place under both names, so that the new one is
/// put over it in one step and no power cut finds the folder without its program.
#[cfg(unix)]
fn set_aside(at: &Path, kept: &Path) -> std::io::Result<()> {
    if at.is_dir() {
        return fs::rename(at, kept);
    }
    fs::hard_link(at, kept).or_else(|_| fs::copy(at, kept).map(|_| ()))
}

/// Moves what is at `at` to `kept`: Windows puts nothing over a program that runs, and lets it be
/// renamed. Between this and the new file's rename the folder has no program; after a power cut
/// right there it is in `updates/previous`.
#[cfg(not(unix))]
fn set_aside(at: &Path, kept: &Path) -> std::io::Result<()> {
    fs::rename(at, kept)
}

/// Puts back what [`replace`] moved, last first.
fn undo(moved: &[(PathBuf, PathBuf)]) {
    for (from, to) in moved.iter().rev() {
        if let Err(error) = fs::rename(to, from) {
            error!("update", "could not put back {}: {error}", from.display());
        }
    }
}

/// Waits until a server of this folder that restarted itself has exited (it holds the restart
/// lock until then), so this one finds its databases and port free.
pub fn wait_for_earlier_run(folder: &Path) {
    let path = folder.join(RESTART_LOCK);
    let Ok(file) = fs::File::open(&path) else {
        return;
    };
    let _ = file.lock();
    drop(file);
    let _ = fs::remove_file(&path);
}

/// The restart lock of `folder`, made with its folder (a server that never staged a build has
/// none yet) and held.
#[cfg(any(not(unix), test))]
pub(super) fn hold_restart_lock(folder: &Path) -> std::io::Result<fs::File> {
    fs::create_dir_all(folder)?;
    let lock = fs::File::create(folder.join(RESTART_LOCK))?;
    lock.lock()?;
    Ok(lock)
}

/// Runs `program` again with this run's arguments, in place of this process. Returns only when
/// it could not.
#[cfg(unix)]
pub fn run_again(program: &Path, _folder: &Path) -> anyhow::Error {
    use std::os::unix::process::CommandExt;
    let error = std::process::Command::new(program)
        .args(std::env::args_os().skip(1))
        .exec();
    anyhow::Error::new(error).context("starting the server again")
}

/// Runs `program` again with this run's arguments, in the same console, and exits; the new
/// program waits for this one to be gone ([`wait_for_earlier_run`]). Returns only when it could
/// not start it.
#[cfg(not(unix))]
pub fn run_again(program: &Path, folder: &Path) -> anyhow::Error {
    let started = (|| -> anyhow::Result<fs::File> {
        let lock = hold_restart_lock(folder)?;
        std::process::Command::new(program)
            .args(std::env::args_os().skip(1))
            .spawn()?;
        Ok(lock)
    })();
    match started {
        // The lock goes with this process.
        Ok(_lock) => std::process::exit(0),
        Err(error) => error.context("starting the server again"),
    }
}
