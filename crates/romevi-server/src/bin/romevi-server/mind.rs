// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The process that minds the server.
//!
//! `serve` runs as two processes of the same program: the first starts the second, which is the
//! server, and waits for it. There are two reasons. A program that runs cannot be replaced on
//! Windows, and one that starts another and ends leaves the console window, the script or the
//! service that started it behind: when the server ends to take up a new build, the first one puts
//! it in place and starts it; when a new build ends without having come up, however that happened,
//! it puts the one before back. And a server the owner controls from the portal, or restarts at
//! planned times, needs someone there while it is down ([`crate::keeper`]). Whoever started the
//! server sees one program that runs all the time.
use std::{
    fs::File,
    io::Write,
    path::Path,
    process::{Command, exit},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use anyhow::Result;
use romevi_server::update::{self, Start};
use romevi_server::{info, warn};

use crate::closing;
use crate::keeper::{Follows, Keeper, Wanted};
use crate::updates::{Program, RESTART_CODE, put_back};

/// The exit code of a server that stays down until the portal starts it.
pub(crate) const STAY_DOWN_CODE: i32 = 76;
/// The exit code of a server whose license key runs another one: no build's fault.
const KEY_IN_USE: i32 = 3;
/// The exit code of a server whose portal would list the address its relays hide.
const RELAYS_UNSUPPORTED: i32 = 4;
/// The exit code of a server that Windows ended with its window or the session
/// (`STATUS_CONTROL_C_EXIT`).
const CLOSED_BY_WINDOWS: i32 = 0xC000_013A_u32.cast_signed();
/// The exit code when a server ended without one.
const NO_CODE: i32 = 1;

/// Whether `serve` is to run as two processes, unless this is the minded one: on Windows for a
/// published build, and everywhere for a server that needs a keeper (`kept`).
pub(crate) fn wanted(published: bool, kept: bool) -> bool {
    ((cfg!(windows) && published) || kept) && !is_minded()
}

/// Whether another process of the same program started this one and waits for it.
pub(crate) fn is_minded() -> bool {
    std::env::var_os(update::MINDED).is_some()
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
    /// Someone stopped it: wait for an order.
    Wait,
    /// It ended by itself, with this code: the keeper decides.
    Ended(i32),
}

/// What comes after a server that ended with `code`, while its build is `on_trial` or not,
/// someone `asked` this program to stop or not, and a keeper is there (`kept`) or not.
fn next(code: i32, on_trial: bool, asked: bool, kept: bool) -> Next {
    match code {
        RESTART_CODE if !asked => Next::TakeUp,
        STAY_DOWN_CODE if kept && !asked => Next::Wait,
        0 | KEY_IN_USE | RELAYS_UNSUPPORTED | CLOSED_BY_WINDOWS => Next::End(code),
        RESTART_CODE | STAY_DOWN_CODE => Next::End(0),
        _ if on_trial && !asked => Next::GoBack,
        _ if kept && !asked => Next::Ended(code),
        _ => Next::End(code),
    }
}

/// Someone asked this program to stop.
static ASKED: AtomicBool = AtomicBool::new(false);
/// Held while this program runs: the server closes itself once it is free ([`watch`]).
static LOCK: Mutex<Option<File>> = Mutex::new(None);

/// Frees the lock, with `why` left in its file for the server.
fn free_lock(why: &str) {
    if let Some(lock) = LOCK.lock().unwrap_or_else(|e| e.into_inner()).take() {
        free(lock, why);
    }
}

fn free(mut lock: File, why: &str) {
    let _ = lock.write_all(why.as_bytes());
    let _ = lock.unlock();
}

/// This program is asked to stop. The server is told by the lock: a service may tell this process
/// alone, and Windows tells the processes of a closing window one after the other. This process
/// ends once the server has.
fn on_stop(why: &str) {
    ASKED.store(true, Ordering::Release);
    free_lock(why);
}

/// One run of the server: its exit code and how long it ran.
fn run(server: &mut Command, keeper: Option<&Arc<Keeper>>) -> (i32, Duration) {
    let began = std::time::Instant::now();
    let ended = match keeper {
        Some(keeper) => keeper.run(server),
        None => server
            .status()
            .map(|status| (status.code(), began.elapsed())),
    };
    match ended {
        Ok((code, ran)) => (code.unwrap_or(NO_CODE), ran),
        Err(error) => {
            warn!("update", "the server program does not start: {error}");
            (NO_CODE, began.elapsed())
        }
    }
}

/// Minds the server until it ends for good, with a keeper when one is `wanted`; never returns once
/// it has started one. An error when it cannot: then the server runs in this process.
pub(crate) fn mind(program: &Program, wanted: Option<Wanted>) -> Result<()> {
    std::fs::create_dir_all(&program.folder)?;
    let name = format!("mind-{}.lock", std::process::id());
    let lock = File::create(program.folder.join(&name))?;
    lock.lock()?;
    *LOCK.lock().unwrap_or_else(|e| e.into_inner()) = Some(lock);
    closing::on_stop(on_stop)?;
    let keeper = wanted.map(Keeper::begin);
    let (mut build, mut again) = (program.this.build, false);
    loop {
        if ASKED.load(Ordering::Acquire) {
            // Between two runs: nothing is known of the build that would come now.
            leave(program, &name, 0);
        }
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
        let (code, ran) = run(&mut server, keeper.as_ref());
        let asked = ASKED.load(Ordering::Acquire);
        if asked {
            // A start someone ended says nothing of the build.
            forget(program, build);
        }
        let on_trial = update::on_trial(&program.folder, build);
        match next(code, on_trial, asked, keeper.is_some()) {
            Next::End(code) => end(program, &name, build, code),
            Next::TakeUp => {
                keeper.iter().for_each(|keeper| keeper.came_up());
                build = program.put_staged_in_place(build).or(build);
            }
            Next::GoBack => build = back(program, build, "it did not start"),
            after @ (Next::Wait | Next::Ended(_)) => {
                let on = keeper
                    .as_ref()
                    .is_some_and(|keeper| goes_on(keeper, &after, ran));
                if !on {
                    let code = match after {
                        Next::Ended(code) if !ASKED.load(Ordering::Acquire) => code,
                        _ => 0,
                    };
                    end(program, &name, build, code);
                }
                // A build staged while it was down is taken up now.
                build = program.put_staged_in_place(build).or(build);
            }
        }
        again = true;
    }
}

/// Waits as the keeper decides after the server ended; false when this program ends too.
fn goes_on(keeper: &Keeper, after: &Next, ran: Duration) -> bool {
    if *after == Next::Wait {
        keeper.came_up();
        return keeper.wait(ran, true, &ASKED);
    }
    match keeper.ended(ran) {
        Follows::End => false,
        Follows::Again(wait) => keeper.pause(wait, &ASKED),
        Follows::Wait => keeper.wait(ran, false, &ASKED),
    }
}

/// Ends this program with `code`, as the server did.
fn end(program: &Program, name: &str, build: Option<u64>, code: i32) -> ! {
    if let (0, Some(build)) = (code, build)
        && update::on_trial(&program.folder, Some(build))
    {
        update::confirm(&program.folder, build);
    }
    leave(program, name, code)
}

fn leave(program: &Program, name: &str, code: i32) -> ! {
    free_lock("");
    let _ = std::fs::remove_file(program.folder.join(name));
    romevi_server::log::flush();
    exit(code)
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

/// Calls `gone` with the reason when the process that minds this server is asked to stop, or is
/// gone (ended from outside): a server nobody minds could not take up a new build and would hold
/// its port against the next start.
pub(crate) fn watch(gone: impl FnOnce(&str) + Send + 'static) {
    let (Some(name), Ok(program)) = (std::env::var_os(update::MINDED), std::env::current_exe())
    else {
        return;
    };
    let path = update::folder(&program).join(name);
    thread::spawn(move || {
        if let Some(why) = freed(&path) {
            let _ = std::fs::remove_file(&path);
            gone(&why);
        }
    });
}

/// Waits until the other process no longer holds the lock at `path`, and gives the reason it left.
fn freed(path: &Path) -> Option<String> {
    let lock = File::open(path).ok()?;
    lock.lock_shared().ok()?;
    let why = std::io::read_to_string(&lock).unwrap_or_default();
    Some(match why.is_empty() {
        true => "the process that started it is gone".to_owned(),
        false => why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_ends_is_followed_by_what_its_end_says() {
        for kept in [false, true] {
            assert_eq!(next(0, true, false, kept), Next::End(0));
            assert_eq!(next(0, false, false, kept), Next::End(0));
            assert_eq!(next(RESTART_CODE, false, false, kept), Next::TakeUp);
            assert_eq!(next(RESTART_CODE, false, true, kept), Next::End(0));
            // Only a build on trial is taken back, and not when someone closed the window.
            assert_eq!(next(1, true, false, kept), Next::GoBack);
            assert_eq!(next(i32::MIN, true, false, kept), Next::GoBack);
            assert_eq!(next(1, true, true, kept), Next::End(1));
            // Closed by Windows before this program heard of it.
            let closed = next(CLOSED_BY_WINDOWS, true, false, kept);
            assert_eq!(closed, Next::End(CLOSED_BY_WINDOWS));
            let in_use = Next::End(KEY_IN_USE);
            assert_eq!(next(KEY_IN_USE, true, false, kept), in_use);
        }
    }

    #[test]
    fn a_keeper_waits_after_a_stop_and_decides_after_a_crash() {
        assert_eq!(next(STAY_DOWN_CODE, false, false, true), Next::Wait);
        assert_eq!(next(STAY_DOWN_CODE, false, false, false), Next::End(0));
        assert_eq!(next(STAY_DOWN_CODE, false, true, true), Next::End(0));
        assert_eq!(next(1, false, false, true), Next::Ended(1));
        assert_eq!(next(1, false, false, false), Next::End(1));
        assert_eq!(next(1, false, true, true), Next::End(1));
    }

    #[test]
    fn the_server_hears_why_the_process_that_minds_it_stops() {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-mind-{}.lock", u64::from_le_bytes(random));
        let path = std::env::temp_dir().join(name);
        for (left, heard) in [
            ("its window closed", "its window closed"),
            ("", "the process that started it is gone"),
        ] {
            let lock = File::create(&path).unwrap();
            lock.lock().unwrap();
            free(lock, left);
            assert_eq!(freed(&path).as_deref(), Some(heard));
        }
        std::fs::remove_file(&path).unwrap();
    }
}
