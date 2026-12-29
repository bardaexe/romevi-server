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

use super::program_name;
use super::stage::{PACKAGE, STAGED, in_place, marker, remove};
use super::state::{Counted, State};

/// Where the files a build replaced are kept, until the next build replaces them.
pub(crate) const PREVIOUS: &str = "previous";
/// What a program of an earlier build is called while it still runs and its folder is needed,
/// with a number after it.
const STILL_RUNNING: &str = "running-";
/// How many programs may still run so.
const MOST_RUNNING: u32 = 16;
/// How often a build's files may fail to be put in place before it is left alone.
const MOST_FAILURES: u32 = 3;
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

/// Set for a program the server started again by itself: nobody watches this start, so it waits
/// for a portal that does not answer.
pub const RESTARTED: &str = "ROMEVI_SERVER_RESTARTED";
/// Set for a server another process of the same program minds (Windows): the name of the file in
/// the updates folder which that process holds locked for as long as it lives.
pub const MINDED: &str = "ROMEVI_SERVER_MINDED";

/// Puts the build staged in `folder` in place of `program` and the files beside it. Returns its
/// number when it did; nothing when no build is staged, or the staged one is not newer than
/// `this_build` or was taken back before (it is removed). A build that fails to be put in place
/// [`MOST_FAILURES`] times is not tried again.
pub fn apply_staged(
    folder: &Path,
    program: &Path,
    this_build: Option<u64>,
) -> anyhow::Result<Option<u64>> {
    let staged = folder.join(STAGED);
    if !staged.is_dir() {
        return Ok(None);
    }
    let marked = marker(&staged);
    let build = marked.as_ref().and_then(|m| m.get("build")?.as_u64());
    let platform = marked.as_ref().and_then(|m| m.get("platform")?.as_str());
    let (Some(build), Some(platform)) = (build, platform) else {
        remove(&staged)?;
        bail!("the staged build was incomplete and is removed");
    };
    // Another server of this folder may have put it in place already.
    let have = this_build.max(in_place(folder).filter(|_| this_build.is_some()));
    if have.is_some_and(|have| build <= have) || not_again(folder, build) {
        remove(&staged)?;
        return Ok(None);
    }
    match put_in_place(folder, program, &staged, platform) {
        Ok(()) => {
            State::change(folder, |state| {
                state.before = this_build;
                state.trying = None;
                state.stuck = None;
            });
            Ok(Some(build))
        }
        Err(error) => {
            State::change(folder, |state| {
                state.stuck = Some(Counted::another(state.stuck, build));
            });
            Err(error.context("putting the new build in place; the old one stays"))
        }
    }
}

/// Whether `build` is not to be installed any more: it did not start here, or its files could not
/// be put in place. A newer one is.
pub(crate) fn not_again(folder: &Path, build: u64) -> bool {
    let state = State::read(folder);
    let stuck = state.stuck.filter(|stuck| stuck.times >= MOST_FAILURES);
    state.refused.max(stuck.map(|stuck| stuck.build)) >= Some(build)
}

/// Moves the files of the build in `staged` to `program` and beside it, and what they replace to
/// `updates/previous`; all of it or nothing.
fn put_in_place(
    folder: &Path,
    program: &Path,
    staged: &Path,
    platform: &str,
) -> anyhow::Result<()> {
    let directory = program.parent().context("the program's folder")?;
    let program_file = program.file_name().context("the program's name")?;
    let previous = folder.join(PREVIOUS);
    clear_previous(folder, &previous, program_file.as_ref())?;
    fs::create_dir_all(&previous)?;
    if !staged.join(program_name(platform)).is_file() {
        bail!("the staged build has no program");
    }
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
    let package = folder.join(PACKAGE);
    let done = flushed(&pairs)
        .and_then(|()| replace(&pairs, directory, &previous, &mut moved))
        .and_then(|()| {
            remove(&package)?;
            Ok(fs::rename(staged, &package)?)
        });
    if done.is_err() {
        undo(&moved);
    }
    done
}

/// Empties `updates/previous`. On Windows the program in it may still run (it minds the server
/// that took its place), and a program that runs can be moved but not deleted.
fn clear_previous(folder: &Path, previous: &Path, program: &Path) -> anyhow::Result<()> {
    let running = |number: u32| folder.join(format!("{STILL_RUNNING}{number}"));
    for number in 0..MOST_RUNNING {
        let _ = fs::remove_file(running(number));
    }
    if remove(previous).is_ok() {
        return Ok(());
    }
    let free = (0..MOST_RUNNING).map(running).find(|name| !name.exists());
    if let Some(free) = free {
        fs::rename(previous.join(program), free)?;
    }
    remove(previous)
}

/// Waits until the new files are on the disk, before anything is replaced: a power cut right after
/// would else leave the name of a new file with nothing in it.
fn flushed(pairs: &[(PathBuf, PathBuf)]) -> anyhow::Result<()> {
    for (from, _) in pairs {
        if from.is_file() {
            flush(from).with_context(|| format!("writing {}", from.display()))?;
        }
    }
    Ok(())
}

/// Moves each file of `pairs` to its name in `directory`, the file it replaces first to
/// `previous`. Every move done is added to `moved`, so it can be undone.
pub(crate) fn replace(
    pairs: &[(PathBuf, PathBuf)],
    directory: &Path,
    previous: &Path,
    moved: &mut Vec<(PathBuf, PathBuf)>,
) -> anyhow::Result<()> {
    for (from, name) in pairs {
        if !from.exists() {
            continue;
        }
        let to = directory.join(name);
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

/// Waits until a file's bytes are on the disk.
fn flush(path: &Path) -> std::io::Result<()> {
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
pub(crate) fn undo(moved: &[(PathBuf, PathBuf)]) {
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
        .env(RESTARTED, "1")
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
            .env(RESTARTED, "1")
            .env_remove(MINDED)
            .spawn()?;
        Ok(lock)
    })();
    match started {
        // The lock goes with this process.
        Ok(_lock) => std::process::exit(0),
        Err(error) => error.context("starting the server again"),
    }
}
