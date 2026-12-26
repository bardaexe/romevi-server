// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the session thread and the game's main thread share of the streamed assets: the files
//! waiting to be given to the game, what became of each, the models not live yet, and the state
//! the server is told.

use super::place::Placed;
use romevi_game::stream::{Outcome, Routes};
use romevi_session::assets::Kind;
use romevi_session::assets::state::{Failure, Report, State};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard};

/// The shared state.
#[derive(Debug, Default)]
pub struct Shared {
    /// Placed files the main thread has not offered yet.
    pub pending: VecDeque<Placed>,
    /// What the routes gave, kept for the game's life.
    pub routes: Routes,
    /// Per key, what became of the file offered last.
    pub outcomes: BTreeMap<String, Outcome>,
    /// The keys the running resources stream now (the last index).
    pub listed: BTreeSet<String>,
    /// Model keys (64-bit) of streamed models not live in the game yet: nothing asks the game
    /// for them meanwhile.
    pub waiting: BTreeMap<u64, BTreeSet<String>>,
    /// Bytes in the cache of the total, while downloading.
    pub downloading: Option<(u64, u64)>,
    /// Why the assets were refused, if they were.
    pub failure: Option<Failure>,
    /// Whether the server said what it streams yet.
    pub known: bool,
    /// The total size of the last index.
    pub total: u64,
    /// The streamed textures: their stores, their names and what the game holds.
    pub textures: super::textures::Textures,
    /// The development trial's files.
    pub trial: super::trial::Trial,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// The shared state, under its lock.
pub fn lock() -> MutexGuard<'static, Option<Shared>> {
    let mut shared = SHARED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    shared.get_or_insert_with(Shared::default);
    shared
}

/// Whether a server's streamed file or texture was given to the game in this game run: the game
/// keeps it until it ends (a switch then restarts the game).
pub(crate) fn gave_anything() -> bool {
    lock()
        .as_ref()
        .is_some_and(|shared| shared.routes.given() > 0 || shared.textures.wanted())
}

/// Whether something the server replaces was loaded by the game before: the server's applies only after a
/// restart of the game.
pub(crate) fn needs_a_restart() -> bool {
    lock()
        .as_ref()
        .is_some_and(|shared| shared.report().state == State::Restart)
}

/// Whether files of `kind` name a model the game spawns by name (its key is the name's).
pub fn names_a_model(kind: Kind) -> bool {
    matches!(kind, Kind::Model | Kind::Archetypes)
}

/// The game's name of an asset key (`zdr:garage_shelf` -> `garage_shelf`).
pub fn stem_of(key: &str) -> &str {
    key.split_once(':').map_or(key, |(_, stem)| stem)
}

impl Shared {
    /// The server streams these files now (`(key, kind, registers)`): models among them wait
    /// until their files are live.
    pub fn listed(&mut self, files: &[(String, Kind, bool)], total: u64) {
        self.known = true;
        self.total = total;
        self.failure = None;
        self.listed = files.iter().map(|(key, ..)| key.clone()).collect();
        for (key, kind, registers) in files {
            let live = self.outcomes.get(key).is_some_and(|outcome| outcome.live());
            if names_a_model(*kind) && *registers && !live {
                let model = romevi_natives::model_key(stem_of(key));
                self.waiting.entry(model).or_default().insert(key.clone());
            }
        }
    }

    /// What became of a file: a model with no file left waiting is live (or will not be).
    pub fn offered(&mut self, key: &str, outcome: Outcome) {
        self.outcomes.insert(key.to_owned(), outcome);
        let model = romevi_natives::model_key(stem_of(key));
        if let Some(keys) = self.waiting.get_mut(&model) {
            keys.remove(key);
            if keys.is_empty() {
                self.waiting.remove(&model);
            }
        }
    }

    /// The state the server is told.
    pub fn report(&self) -> Report {
        let failure = self.failure.or_else(|| {
            let refused = self.textures.refused();
            refused.is_some().then_some(Failure::Build)
        });
        let (state, bytes, total) = if let Some(failure) = failure {
            return Report {
                state: State::Refused,
                bytes: 0,
                total: self.total,
                failure: Some(failure),
            };
        } else if !self.known {
            (State::Unknown, 0, 0)
        } else if let Some((bytes, total)) = self.downloading {
            (State::Downloading, bytes, total)
        } else if !self.pending.is_empty() || self.textures.pending() {
            (State::Downloading, self.total, self.total)
        } else if self.textures.restart()
            || self.listed.iter().any(|key| {
                self.outcomes
                    .get(key)
                    .is_some_and(|outcome| outcome.after_restart())
            })
        {
            (State::Restart, self.total, self.total)
        } else {
            (State::Ready, self.total, self.total)
        };
        Report {
            state,
            bytes,
            total,
            failure: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_waits_until_its_files_are_live_and_the_state_follows() {
        let mut shared = Shared::default();
        assert_eq!(shared.report().state, State::Unknown);
        let files = vec![
            ("zdr:shelf".to_owned(), Kind::Model, true),
            ("ztyp:shelf".to_owned(), Kind::Archetypes, true),
            ("zcd:dance".to_owned(), Kind::Animation, false),
        ];
        shared.listed(&files, 300);
        shared.downloading = Some((100, 300));
        assert_eq!(shared.report().state, State::Downloading);
        let shelf = romevi_natives::model_key("shelf");
        assert_eq!(shared.waiting[&shelf].len(), 2);
        shared.downloading = None;
        shared.offered("zdr:shelf", Outcome::Added);
        assert!(shared.waiting.contains_key(&shelf));
        shared.offered("ztyp:shelf", Outcome::Added);
        assert!(shared.waiting.is_empty());
        assert_eq!(shared.report().state, State::Ready);
        shared.offered("zdr:shelf", Outcome::Differs);
        assert_eq!(shared.report().state, State::Restart);
        shared.failure = Some(Failure::Declined);
        assert_eq!(shared.report().failure, Some(Failure::Declined));
    }
}
