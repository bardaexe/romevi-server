// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The recordings the player's launcher lists (Settings › General › Privacy): the only place that
//! shows one, so a recording starts only once the launcher said it lists it ([`shown`]), and ends
//! when the player ends it there or the launcher answers no more ([`over`]). Whatever the player
//! answered counts the same, "Only this time" too. Nothing of it is kept.
//!
//! The launcher is told at once of a start and an end, and every [`TOLD_EVERY`] while one runs
//! ([`due`], [`heard`]; `crate::pages::permissions`' thread asks). It forgets what it is not
//! told of any more, so a game that is gone leaves nothing in the list.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_session::capture::Kind;
use romevi_session::record::End;
use serde::Deserialize;
use serde_json::Value;

use crate::platform::launcher::{Error, RunningCapture};

/// How often the launcher is told while a recording runs: an end pressed there counts within this.
const TOLD_EVERY: Duration = Duration::from_millis(500);
/// A launcher silent this long is gone: no recording runs without it, and nothing it allowed counts.
pub(crate) const LOST_AFTER: Duration = Duration::from_secs(5);

struct Entry {
    kind: Kind,
    since: Instant,
    /// The launcher said it lists it.
    shown: bool,
    /// The player ended it there.
    ended: bool,
}

#[derive(Default)]
struct State {
    recordings: BTreeMap<u64, Entry>,
    /// Something changed since the launcher was last told.
    changed: bool,
    told: Option<Instant>,
    /// When the launcher last answered.
    heard: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    work(state.get_or_insert_with(State::default))
}

/// Recording `id` of `kind` is to be listed, from `now` on, if it is not yet.
pub(crate) fn list(id: u64, kind: Kind, now: Instant) {
    with(|state| {
        if state.recordings.contains_key(&id) {
            return;
        }
        state.changed = true;
        // What the launcher said before is of an earlier recording.
        if state.recordings.is_empty() {
            state.heard = Some(now);
        }
        state.recordings.insert(
            id,
            Entry {
                kind,
                since: now,
                shown: false,
                ended: false,
            },
        );
    });
}

/// Recording `id` is over: it goes from the list.
pub(crate) fn unlist(id: u64) {
    with(|state| state.changed |= state.recordings.remove(&id).is_some());
}

/// Whether the launcher lists recording `id`.
pub(crate) fn shown(id: u64) -> bool {
    with(|state| state.recordings.get(&id).is_some_and(|entry| entry.shown))
}

/// Why recording `id` must end at `now`, if it must: the player ended it in the launcher, or the
/// launcher is gone.
pub(crate) fn over(id: u64, now: Instant) -> Option<End> {
    with(|state| {
        let entry = state.recordings.get(&id)?;
        if entry.ended {
            return Some(End::Player);
        }
        let heard = state.heard?;
        (now.saturating_duration_since(heard) >= LOST_AFTER).then_some(End::Failed)
    })
}

/// What the launcher is to be told at `now`, if anything: every recording that runs.
pub(crate) fn due(now: Instant) -> Option<Vec<RunningCapture>> {
    with(|state| {
        let again = !state.recordings.is_empty()
            && state
                .told
                .is_none_or(|told| now.saturating_duration_since(told) >= TOLD_EVERY);
        if !state.changed && !again {
            return None;
        }
        state.changed = false;
        state.told = Some(now);
        let running = state.recordings.iter().map(|(id, entry)| RunningCapture {
            id: *id,
            kind: entry.kind.name().to_owned(),
            seconds: now.saturating_duration_since(entry.since).as_secs(),
        });
        Some(running.collect())
    })
}

/// The launcher's answer: the recordings it lists, and those the player ended there.
#[derive(Debug, Default, Deserialize)]
struct Heard {
    #[serde(default)]
    listed: Vec<u64>,
    #[serde(default)]
    end: Vec<u64>,
}

/// The launcher answered at `now`, or did not.
pub(crate) fn heard(answer: Result<Value, Error>, now: Instant) {
    let Ok(answer) = answer else {
        with(|state| state.changed = true);
        return;
    };
    let heard: Heard = serde_json::from_value(answer).unwrap_or_default();
    with(|state| {
        state.heard = Some(now);
        for (id, entry) in &mut state.recordings {
            entry.shown |= heard.listed.contains(id);
            entry.ended |= heard.end.contains(id);
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// As if the launcher said it lists recording `id`.
    pub(crate) fn listed_now(id: u64, now: Instant) {
        heard(Ok(json!({ "listed": [id] })), now);
    }

    /// As if the player ended recording `id` in the launcher.
    pub(crate) fn ended_now(id: u64, now: Instant) {
        heard(Ok(json!({ "listed": [id], "end": [id] })), now);
    }

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        let alone = crate::pages::permissions::tests::ALONE
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *STATE.lock().unwrap_or_else(PoisonError::into_inner) = None;
        alone
    }

    #[test]
    fn a_recording_is_shown_once_the_launcher_says_so_and_ends_where_it_is_shown() {
        let _alone = alone();
        let start = Instant::now();
        assert_eq!(due(start), None, "nothing to tell");
        list(4, Kind::Microphone, start);
        assert!(!shown(4));
        let told = due(start).unwrap();
        assert_eq!((told[0].id, told[0].kind.as_str()), (4, "microphone"));
        assert_eq!(due(start), None, "told once");
        listed_now(4, start);
        assert!(shown(4));
        assert_eq!(over(4, start), None);
        let later = start + TOLD_EVERY * 4;
        assert_eq!(due(later).unwrap()[0].seconds, 2, "told again as it runs");
        heard(Ok(json!({ "listed": [4], "end": [4] })), later);
        assert_eq!(over(4, later), Some(End::Player));
        unlist(4);
        assert_eq!(due(later), Some(Vec::new()), "its end is told at once");
        assert_eq!(due(later + LOST_AFTER), None, "then nothing");
    }

    #[test]
    fn without_a_launcher_nothing_is_shown_and_what_runs_ends() {
        let _alone = alone();
        let start = Instant::now();
        list(5, Kind::Microphone, start);
        due(start);
        let unknown = || Err(Error::Refused("unknown request".into()));
        heard(unknown(), start);
        assert!(!shown(5));
        listed_now(5, start);
        heard(unknown(), start + LOST_AFTER);
        assert_eq!(over(5, start + LOST_AFTER / 2), None);
        assert_eq!(over(5, start + LOST_AFTER), Some(End::Failed));
        unlist(5);
    }
}
