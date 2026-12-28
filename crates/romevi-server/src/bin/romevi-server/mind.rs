// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The process that minds a published server on Windows.
//!
//! A program that runs cannot be replaced there, and one that starts another and ends leaves the
//! console window, the script or the service that started it behind. So `serve` runs as two
//! processes of the same program: the first starts the second, which is the server, and waits
//! for it. When the server ends to take up a new build, the first one puts it in place and starts
//! it; when a new build ends without having come up, however that happened, it puts the one before
//! back. Whoever started the server sees one program that runs all the time.
use std::{
    fs::File,
    process::{Command, exit},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use anyhow::{Context, Result};
use romevi_server::update::{self, Start};
use romevi_server::{info, warn};

use crate::updates::{Program, RESTART_CODE, put_back};

/// The exit code of a server whose license key runs another one: no build's fault.
const KEY_IN_USE: i32 = 3;
/// The exit code when a server ended without one.
const NO_CODE: i32 = 1;

/// Whether `serve` is to run as two processes: on Windows, for a published build that is not
/// itself the minded one.
pub(crate) fn wanted(program: &Program) -> bool {
    cfg!(windows) && program.this.build.is_some() && std::env::var_os(update::MINDED).is_none()
}

/// What comes after a server ended.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// End with this code, as the server did.
    End(i32),
    /// Put the staged build in place and start again.
    TakeUp,
    /// Take the build back and start the one before.
    GoBack,
}

/// What comes after a server that ended with `code`, while its build is `on_trial` or not, and
/// someone `asked` this program to stop or not.
fn next(code: i32, on_trial: bool, asked: bool) -> Next {
    match code {
        RESTART_CODE => Next::TakeUp,
        0 | KEY_IN_USE => Next::End(code),
        _ if on_trial && !asked => Next::GoBack,
        _ => Next::End(code),
    }
}

/// Minds the server until it ends for good; never returns once it has started one. An error when
/// it cannot: then the server runs in this process.
pub(crate) fn mind(program: &Program) -> Result<()> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    std::fs::create_dir_all(&program.folder)?;
    let name = format!("mind-{}.lock", std::process::id());
    let lock = File::create(program.folder.join(&name))?;
    lock.lock()?;
    // Ctrl+C and a closing window reach the server too, which closes itself; this one waits.
    ctrlc::set_handler(|| ASKED.store(true, Ordering::Release))
        .context("installing the shutdown handler")?;
    let (mut build, mut again) = (program.this.build, false);
    loop {
        if program.begin(build) == Start::GoBack {
            build = back(program, build, "it did not come up in its last starts");
        }
        let mut server = Command::new(&program.path);
        server
            .args(std::env::args_os().skip(1))
            .env(update::MINDED, &name);
        if again {
            server.env(update::RESTARTED, "1");
        }
        let code = match server.status() {
            Ok(status) => status.code().unwrap_or(NO_CODE),
            Err(error) => {
                warn!("update", "the server program does not start: {error}");
                NO_CODE
            }
        };
        let asked = ASKED.load(Ordering::Acquire);
        if asked {
            // A start someone ended says nothing of the build.
            forget(program, build);
        }
        match next(code, update::on_trial(&program.folder, build), asked) {
            Next::End(code) => {
                if let (0, Some(build)) = (code, build)
                    && update::on_trial(&program.folder, Some(build))
                {
                    update::confirm(&program.folder, build);
                }
                drop(lock);
                let _ = std::fs::remove_file(program.folder.join(&name));
                romevi_server::log::flush();
                exit(code);
            }
            Next::TakeUp => build = program.put_staged_in_place(build).or(build),
            Next::GoBack => build = back(program, build, "it did not start"),
        }
        again = true;
    }
}

/// A trial that was not decided goes on at the next start.
fn forget(program: &Program, build: Option<u64>) {
    if update::on_trial(&program.folder, build) {
        update::not_its_fault(&program.folder);
    }
}

/// Puts the build before back in place of `build`. One that keeps no state (build 14 and older)
/// does not know it is minded: it runs on its own then, as it always did, and this process ends.
fn back(program: &Program, build: Option<u64>, why: &str) -> Option<u64> {
    let this = build?;
    match put_back(program, this, why) {
        Some(None) => {
            let error = update::run_again(&program.path, &program.folder);
            warn!("update", "{error:#}");
            exit(NO_CODE)
        }
        Some(before) => before,
        None => {
            // Nothing to go back to: what is there is started as it is, once more.
            info!("update", "build {this} is started again as it is");
            update::confirm(&program.folder, this);
            build
        }
    }
}

/// Calls `gone` when the process that minds this server is gone (ended from outside): a server
/// nobody minds could not take up a new build and would hold its port against the next start.
pub(crate) fn watch(gone: impl FnOnce() + Send + 'static) {
    let (Some(name), Ok(program)) = (std::env::var_os(update::MINDED), std::env::current_exe())
    else {
        return;
    };
    let path = update::folder(&program).join(name);
    thread::spawn(move || {
        // Granted once the other process no longer holds it.
        let Ok(lock) = File::open(&path) else { return };
        if lock.lock_shared().is_ok() {
            drop(lock);
            let _ = std::fs::remove_file(&path);
            gone();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_ends_is_followed_by_what_its_end_says() {
        assert_eq!(next(0, true, false), Next::End(0));
        assert_eq!(next(0, false, false), Next::End(0));
        assert_eq!(next(RESTART_CODE, false, false), Next::TakeUp);
        // Only a build on trial is taken back, and not when someone closed the window.
        assert_eq!(next(1, true, false), Next::GoBack);
        assert_eq!(next(i32::MIN, true, false), Next::GoBack);
        assert_eq!(next(1, true, true), Next::End(1));
        assert_eq!(next(1, false, false), Next::End(1));
        assert_eq!(next(KEY_IN_USE, true, false), Next::End(KEY_IN_USE));
    }
}
