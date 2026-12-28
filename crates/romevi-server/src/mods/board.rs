// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server's threads share of its mods: the set players join with, the one that waits,
//! why nobody may join, and who heard of a crash.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use super::Set;

/// So many different players whose game closed right after loading one mod are no chance.
const CRASHES: usize = 3;
/// The most mods crashes are counted of.
const MAX_COUNTED: usize = 64;

/// What an older launcher, or a game without one, hears.
pub(crate) const NEEDS_LAUNCHER: &str = "This server uses mods. Update ROME VI, then join again.";
/// What a player hears whose launcher has not said yet that the mods are there.
pub(crate) const NOT_READY: &str = "This server's mods are not on your PC yet. Join again.";
/// What players hear when the owner changes the mods while they play.
pub(crate) const CHANGED: &str = "This server changed its mods. Join again.";

/// The state.
#[derive(Default)]
pub(crate) struct Board {
    now: RwLock<Arc<Set>>,
    next: Mutex<Option<Arc<Set>>>,
    closed: RwLock<Option<String>>,
    newer: Mutex<BTreeMap<String, String>>,
    /// By a mod's hash: the profiles whose game closed right after loading it.
    crashed: Mutex<BTreeMap<String, BTreeSet<u64>>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Board {
    /// The set players join with.
    pub(crate) fn set(&self) -> Arc<Set> {
        Arc::clone(&self.now.read().unwrap_or_else(|e| e.into_inner()))
    }

    /// `set` is the one players join with from now on.
    pub(crate) fn put(&self, set: Arc<Set>) {
        *self.now.write().unwrap_or_else(|e| e.into_inner()) = set;
        locked(&self.next).take();
        locked(&self.newer).clear();
    }

    /// `set` waits until it may be put; none when it is the running one.
    pub(crate) fn wait(&self, set: Set) -> bool {
        let other = set.mark != self.set().mark;
        *locked(&self.next) = other.then(|| Arc::new(set));
        other
    }

    /// The set that waits.
    pub(crate) fn waiting(&self) -> Option<Arc<Set>> {
        locked(&self.next).clone()
    }

    /// Nobody may join, for this reason; or they may again. True when that is news.
    pub(crate) fn close(&self, why: Option<String>) -> bool {
        let mut closed = self.closed.write().unwrap_or_else(|e| e.into_inner());
        let news = *closed != why;
        *closed = why;
        news
    }

    /// Why nobody may join now.
    pub(crate) fn closed(&self) -> Option<String> {
        self.closed
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Newer versions were found, by id: those not said before.
    pub(crate) fn found_newer(&self, newer: &[(String, String)]) -> Vec<(String, String)> {
        let mut known = locked(&self.newer);
        let news = newer
            .iter()
            .filter(|(id, version)| known.get(id) != Some(version));
        let news: Vec<_> = news.cloned().collect();
        *known = newer.iter().cloned().collect();
        news
    }

    /// The newer version of mod `id`, when one was found.
    pub(crate) fn newer(&self, id: &str) -> Option<String> {
        locked(&self.newer).get(id).cloned()
    }

    /// `profile`'s game closed right after loading the program `sha256`: its name once enough
    /// different players said so.
    pub(crate) fn crashed(&self, sha256: &str, profile: Option<u64>) -> Option<String> {
        let set = self.set();
        let name = set.named(sha256)?;
        let mut crashed = locked(&self.crashed);
        if !crashed.contains_key(sha256) && crashed.len() >= MAX_COUNTED {
            return None;
        }
        let players = crashed.entry(sha256.to_owned()).or_default();
        // Only players with an account count, each once: one of them cannot say it for three.
        let first = players.len() < CRASHES && players.insert(profile?);
        (first && players.len() == CRASHES).then(|| name.to_owned())
    }

    /// Why a join is refused: the server is closed for its mods, or the launcher of `ready`
    /// (the mark it said, if it did) does not have them.
    pub(crate) fn refuses(&self, ready: Option<&str>) -> Option<String> {
        if let Some(why) = self.closed() {
            return Some(why);
        }
        let set = self.set();
        if set.mods.is_empty() {
            return None;
        }
        match ready {
            Some(mark) if mark == set.mark => None,
            Some(_) => Some(NOT_READY.to_owned()),
            None if set.needs_launcher() => Some(NEEDS_LAUNCHER.to_owned()),
            None => None,
        }
    }
}
