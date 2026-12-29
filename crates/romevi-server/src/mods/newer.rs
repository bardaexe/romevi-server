// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which mods have a newer version, looked up once at every start: many places side by side, and
//! never for long. Nothing changes by it. Only a version that passed every check a start makes is
//! recommended; its file then stays here for the start that takes it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use romevi_mods::listing::Deliver;

use super::desk::{Desk, higher};
use super::lock::{Lock, Pinned};
use super::places::NoFile;
use super::settings::{self, Wanted};
use super::source::Source;
use super::viper_mods::passes;

/// After this no further mod is looked up: those left count as not answered.
const LOOK_FOR: Duration = Duration::from_secs(45);
/// How many places are asked at once.
const AT_ONCE: usize = 8;

/// A mod with a newer version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Newer {
    pub id: String,
    pub now: String,
    pub newest: String,
    /// `mods.toml` names a version, which is to be changed; else one is to be written.
    pub written: bool,
    /// Why this server could not take it, as its entry is.
    pub refused: Option<String>,
    /// Players fetch the version in use where only the newest file is given.
    pub gone: bool,
}

/// What came of the look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Looked {
    pub newer: Vec<Newer>,
    /// The mods whose place gave no answer.
    pub silent: Vec<String>,
    /// How many have their newest version.
    pub newest: usize,
}

/// What came of one mod, and the newest version when it passed every check.
enum One {
    Newest,
    Newer(Newer, Option<Box<Pinned>>),
    Silent,
}

/// Looks up every mod that is not the server's own file.
pub(crate) fn look(desk: &Desk<'_>) -> anyhow::Result<Looked> {
    let mut wanted = settings::read(desk.folder)?;
    wanted.retain(|one| one.source != Source::Own);
    let mut lock = Lock::read(desk.folder)?;
    let (next, began) = (AtomicUsize::new(0), Instant::now());
    let found: Mutex<Vec<(usize, One)>> = Mutex::default();
    let work = || {
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = wanted.get(at) else { return };
            let outcome = if began.elapsed() < LOOK_FOR {
                look_up(desk, one, &lock)
            } else {
                One::Silent
            };
            found
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((at, outcome));
        }
    };
    thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(wanted.len()) {
            scope.spawn(work);
        }
    });
    let mut found = found.into_inner().unwrap_or_else(|e| e.into_inner());
    found.sort_by_key(|(at, _)| *at);
    let mut looked = Looked::default();
    let was = lock.clone();
    for (at, one) in found {
        let id = &wanted[at].id;
        match one {
            One::Newest => looked.newest += 1,
            One::Silent => looked.silent.push(id.clone()),
            One::Newer(newer, checked) => {
                if let Some(kept) = lock.mods.get_mut(id)
                    && checked.is_some()
                {
                    kept.newest = checked.map(|pinned| *pinned);
                }
                looked.newer.push(newer);
            }
        }
    }
    if lock != was {
        lock.write(desk.folder)?;
    }
    Ok(looked)
}

fn look_up(desk: &Desk<'_>, wanted: &Wanted, lock: &Lock) -> One {
    let Some(kept) = lock.mods.get(&wanted.id) else {
        return One::Silent;
    };
    let now = &kept.now;
    let fetched_there = || {
        let ready = desk.ready(wanted, now).map(|one| one.row);
        ready.is_ok_and(|row| {
            row.deliver == Deliver::Source && row.second.is_none() && passes(&row.url)
        })
    };
    let newer = |newest: &str, refused: Option<String>| Newer {
        id: wanted.id.clone(),
        now: now.version.clone(),
        newest: newest.to_owned(),
        written: wanted.version.is_some(),
        refused,
        gone: fetched_there(),
    };
    let found = match desk.found(wanted, None) {
        Ok(found) => found,
        Err(why) => {
            return match why.downcast_ref::<NoFile>() {
                Some(no) if higher(&no.version, &now.version) => {
                    One::Newer(newer(&no.version, Some(no.why.clone())), None)
                }
                Some(_) => One::Newest,
                None => {
                    debug!("mods", "{}: {why:#}", wanted.id);
                    One::Silent
                }
            };
        }
    };
    if !higher(&found.version, &now.version) {
        return One::Newest;
    }
    let version = found.version.clone();
    // Looked into at an earlier start, and still the same file.
    let known = kept.newest.clone().filter(|known| {
        let same = |hash: &String| *hash == known.sha256;
        known.version == version && known.seen && found.sha256.as_ref().is_some_and(same)
    });
    let checked = match known {
        Some(known) => Ok(known),
        None => desk.fetched(wanted, found, Some(now)),
    };
    let checked = checked.and_then(|pinned| desk.ready(wanted, &pinned).map(|_| pinned));
    match checked {
        Ok(pinned) => One::Newer(newer(&version, None), Some(Box::new(pinned))),
        Err(why) => One::Newer(newer(&version, Some(format!("{why:#}"))), None),
    }
}
