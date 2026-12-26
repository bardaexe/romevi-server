// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whose face plays the talking clip, and when it is due again. The game cannot be asked whether a face
//! clip still plays (`IS_ENTITY_PLAYING_ANIM` does not see them) nor told to end one, so each turn is kept
//! by time, and the clip is the game's shortest: a mouth goes on for that long at most after speech ended.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

/// The game's dictionary of face clips laid over a face's moods.
pub(super) const DICTIONARY: &str = "face@face_human@gen_male@moods@layering";
/// The game's shortest talking clip in that dictionary.
pub(super) const CLIP: &str = "gm_talking_03_m";
/// How long it runs, as the pull request this came from says: to be seen in the game.
pub(super) const RUNS: Duration = Duration::from_millis(1330);
/// How long before a clip ends the next one starts, so the mouth does not rest between them.
const EARLY: Duration = Duration::from_millis(100);

/// Whose face talks: the local player's own ped or another player's stand-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Who {
    Me,
    Other(PlayerId),
}

/// The faces' turns.
#[derive(Debug, Default)]
pub(super) struct Turns {
    /// When each face's clip ends, of those who talk.
    until: BTreeMap<Who, Instant>,
    /// When the last clip of all ends, whoever's it is.
    last: Option<Instant>,
}

impl Turns {
    pub(super) const fn new() -> Self {
        Self {
            until: BTreeMap::new(),
            last: None,
        }
    }

    /// Those of `talkers` whose clip is due at `now`: they have none, or theirs is about to end. Who
    /// stopped talking is forgotten.
    pub(super) fn due(&mut self, talkers: &[Who], now: Instant) -> Vec<Who> {
        self.until.retain(|who, _| talkers.contains(who));
        let ends = |who: &Who| self.until.get(who).copied();
        let mut due = talkers.to_vec();
        due.retain(|who| {
            ends(who).is_none_or(|until| until.saturating_duration_since(now) <= EARLY)
        });
        due.dedup();
        due
    }

    /// `who`'s clip started at `now`.
    pub(super) fn started(&mut self, who: Who, now: Instant) {
        self.until.insert(who, now + RUNS);
        self.last = Some(now + RUNS);
    }

    /// Whether no clip runs any more at `now`.
    pub(super) fn still(&self, now: Instant) -> bool {
        self.last.is_none_or(|last| last <= now)
    }

    /// Nobody talks here any more; a clip that runs ends by itself.
    pub(super) fn nobody(&mut self) {
        self.until.clear();
    }

    /// Whether a face's turn is still kept.
    pub(super) fn holds(&self) -> bool {
        !self.until.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: Who = Who::Other(PlayerId::new(7));

    #[test]
    fn a_talkers_clip_starts_again_just_before_it_ends_and_not_before() {
        let start = Instant::now();
        let mut turns = Turns::new();
        assert_eq!(turns.due(&[OTHER, OTHER], start), [OTHER]);
        turns.started(OTHER, start);
        let before = start + RUNS - EARLY - Duration::from_millis(1);
        assert!(turns.due(&[OTHER], before).is_empty());
        assert_eq!(turns.due(&[OTHER], start + RUNS - EARLY), [OTHER]);
    }

    #[test]
    fn a_clip_that_did_not_start_is_due_again() {
        let start = Instant::now();
        let mut turns = Turns::new();
        assert_eq!(turns.due(&[Who::Me], start), [Who::Me]);
        assert_eq!(turns.due(&[Who::Me], start), [Who::Me]);
        assert!(turns.still(start) && !turns.holds());
    }

    #[test]
    fn who_stops_talking_gets_nothing_more_and_is_still_once_the_clip_ran_out() {
        let start = Instant::now();
        let mut turns = Turns::new();
        turns.started(OTHER, start);
        turns.started(Who::Me, start + EARLY);
        assert_eq!(turns.due(&[], start + RUNS), []);
        assert!(!turns.holds());
        assert!(!turns.still(start + RUNS), "mine still runs");
        assert!(turns.still(start + EARLY + RUNS));
    }

    #[test]
    fn my_face_and_another_players_run_apart() {
        let start = Instant::now();
        let mut turns = Turns::new();
        turns.started(Who::Me, start);
        let later = start + RUNS / 2;
        assert_eq!(turns.due(&[Who::Me, OTHER], later), [OTHER]);
        turns.started(OTHER, later);
        assert_eq!(turns.due(&[Who::Me, OTHER], start + RUNS), [Who::Me]);
    }
}
