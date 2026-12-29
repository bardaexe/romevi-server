// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! When this DLL brings a version itself: at the first start, with nothing installed; when nothing
//! installed may be loaded and ROME VI's own program does not put it right; and when the loaded version
//! lacks that program, which else brings the new ones. All of it on this DLL's own thread, with the
//! game going on, and used at the next start: the framework has to be there before the title runs, so
//! what is downloaded meanwhile comes too late for this one.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::feed::Why;
use crate::http::Portal;
use crate::install::{Brought, Step};
use crate::package::Package;
use crate::versions::Version;
use crate::words::{self, Words};
use crate::{install, installed, log, manifest, notice, os_updater as os, versions};

/// What ROME VI's own program is told to put the home right.
const REPAIR: &str = "social --repair";
/// Waits before the next try, when the connection failed; the last one stays for as long as the game
/// runs. Progress begins them anew.
const WAITS: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
    Duration::from_secs(60),
];
/// How long the last words stay.
const DONE_STAYS: Duration = Duration::from_secs(45);
const FAILED_STAYS: Duration = Duration::from_secs(20);

/// The version to run: the newest complete one in the home.
pub fn package(home: &Path) -> Option<Package> {
    let (found, passed) = installed::newest(&versions::versions(home), &manifest::keys());
    for (version, why) in passed {
        log::line(&format!("version {version} is passed over: {why}"));
    }
    if found.is_none() {
        log::line(&format!("no complete version in {}", home.display()));
    }
    found
}

/// Without a version to load. The game goes on without ROME VI.
pub fn without_a_version(home: &Path) {
    let versions = &versions::versions(home);
    if repaired(versions) {
        return notice::show(words::done(false), Some(DONE_STAYS));
    }
    match bring(home, true) {
        Ok(Brought::Version(version)) => {
            log::line(&format!(
                "ROME VI {version} is installed: restart the game once"
            ));
            notice::show(words::done(versions.is_empty()), Some(DONE_STAYS));
        }
        Ok(Brought::Another) => log::line("another program of ROME VI is installing it already"),
        Ok(Brought::Nothing(why)) => {
            log::line(&format!("nothing was installed: {why}"));
            notice::show(words::none_yet(), Some(FAILED_STAYS));
        }
        Err(why) => {
            log::line(&format!("ROME VI was not installed: {why}"));
            notice::show(words::failed(&why), Some(FAILED_STAYS));
        }
    }
}

/// With `package` in the game: nothing, unless it lacks ROME VI's own program. The player hears only
/// of what came of it.
pub fn beside(home: &Path, package: &Package) {
    if !package.lacks_its_program(&manifest::keys()) {
        return install::tidy(home);
    }
    log::line("ROME VI's own program is missing or not as signed: looking for it on the portal");
    match bring(home, false) {
        Ok(Brought::Version(version)) => {
            log::line(&format!("ROME VI {version} is there for the next start"));
            notice::show(words::done(false), Some(DONE_STAYS));
        }
        Ok(Brought::Another) => log::line("another program of ROME VI brings it"),
        Ok(Brought::Nothing(why)) => log::line(&format!("nothing was brought: {why}")),
        Err(why) => log::line(&format!("nothing was brought: {why}")),
    }
}

/// Whether ROME VI's own program, where one is as signed, put the home right.
fn repaired(versions: &[(Version, PathBuf)]) -> bool {
    let Some(program) = installed::repairer(versions, &manifest::keys()) else {
        return false;
    };
    log::line("ROME VI's own program repairs its files");
    let ended = os::run(&program.path, REPAIR);
    log::line(&match &ended {
        Ok(0) => "its files are repaired for the next start".to_owned(),
        Ok(code) => format!("it could not repair them (exit code {code})"),
        Err(error) => format!("it could not be started: {error}"),
    });
    matches!(ended, Ok(0))
}

/// The portal's version, tried again for as long as the connection fails. `shown`: the player sees how
/// far it is, and for a while that there is no connection.
fn bring(home: &Path, shown: bool) -> Result<Brought, Why> {
    let portal = Portal::new().ok_or(Why::Offline("Windows' own HTTP is not there".into()))?;
    os::let_the_game_first();
    let furthest = Cell::new(0);
    let told = Cell::new(None::<Words>);
    let tell = |step: Step| {
        if let Step::Downloading { done, .. } = step {
            furthest.set(furthest.get().max(done));
        }
        let words = words::progress(step);
        if shown && told.replace(Some(words.clone())).as_ref() != Some(&words) {
            notice::show(words, None);
        }
    };
    let (mut failed, mut before) = (0, 0);
    loop {
        let brought = install::bring(home, &manifest::keys(), &portal, &os::free_bytes, &tell);
        let why = match brought {
            Err(why) if why.may_pass() => why,
            other => return other,
        };
        if furthest.get() > before {
            (failed, before) = (0, furthest.get());
        }
        log::line(&format!("{why}: trying again"));
        // A game played without a connection is not told of it over and over.
        let last = WAITS.len() - 1;
        if shown && failed <= last {
            told.set(None);
            notice::show(words::waiting(), (failed == last).then_some(FAILED_STAYS));
        }
        std::thread::sleep(WAITS[failed.min(last)]);
        failed += 1;
    }
}
