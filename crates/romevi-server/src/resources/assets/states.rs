// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each player's game last said about the running resources' assets (`assets.state`), and
//! when a change is one the resources hear (`Assets.OnReady`, `Assets.OnFailed`).

use romevi_session::assets::state::{Failure, Report, State};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// The least time between two reports of one game that keep the same state: more often, the
/// newer is dropped (a game sends one a second while downloading).
const MIN_REPORT_GAP: Duration = Duration::from_millis(250);
/// How long a game may get no further with the files of the server's mods before its player is let
/// go. The launcher has downloaded them before the join: here the game only takes them.
pub(crate) const NO_PROGRESS: Duration = Duration::from_secs(5 * 60);

/// A change the resources hear about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Ready,
    Failed(Failure),
}

/// The players' reports.
#[derive(Debug, Default)]
pub(crate) struct States {
    reports: BTreeMap<u64, (Report, Instant)>,
    /// The players whose games had every file once, in this visit.
    settled: BTreeSet<u64>,
    /// Of the others: how far their game was, and since when.
    waiting: BTreeMap<u64, (State, u64, Instant)>,
}

impl States {
    /// `player`'s game reported `report` at `now`: kept (unless it came too soon after the last
    /// with no change), and what the resources hear of it.
    pub(crate) fn report(&mut self, player: u64, report: Report, now: Instant) -> Option<Heard> {
        let report = report.checked();
        let previous = self.reports.get(&player).copied();
        if let Some((last, at)) = previous
            && last.state == report.state
            && now.saturating_duration_since(at) < MIN_REPORT_GAP
        {
            return None;
        }
        self.reports.insert(player, (report, now));
        if matches!(report.state, State::Ready | State::Restart) {
            self.settled.insert(player);
        }
        let before = previous.map(|(last, _)| last.state);
        match report.state {
            State::Ready if before != Some(State::Ready) => Some(Heard::Ready),
            State::Refused if before != Some(State::Refused) => {
                Some(Heard::Failed(report.failure.unwrap_or(Failure::Limit)))
            }
            _ => None,
        }
    }

    /// What `player`'s game last said (nothing yet: unknown, no bytes).
    pub(crate) fn of(&self, player: u64) -> Report {
        self.reports
            .get(&player)
            .map(|(report, _)| *report)
            .unwrap_or_default()
    }

    /// Which of `players` got no further for [`NO_PROGRESS`] and never had every file.
    /// `silent_too`: also those whose games said nothing at all. Each is named once.
    pub(crate) fn stuck(&mut self, players: &[u64], silent_too: bool, now: Instant) -> Vec<u64> {
        self.waiting.retain(|player, _| players.contains(player));
        let mut stuck = Vec::new();
        for player in players {
            let report = self.of(*player);
            let silent = report.state == State::Unknown && !silent_too;
            if silent || report.state == State::Refused || self.settled.contains(player) {
                self.waiting.remove(player);
                continue;
            }
            let at = (report.state, report.bytes);
            let entry = self.waiting.entry(*player).or_insert((at.0, at.1, now));
            if (entry.0, entry.1) != at {
                *entry = (at.0, at.1, now);
            } else if now.saturating_duration_since(entry.2) >= NO_PROGRESS {
                self.waiting.remove(player);
                stuck.push(*player);
            }
        }
        stuck
    }

    /// The player left.
    pub(crate) fn forget(&mut self, player: u64) {
        self.reports.remove(&player);
        self.settled.remove(&player);
        self.waiting.remove(&player);
    }

    /// The running resources' assets changed: every game is to say again.
    pub(crate) fn reset(&mut self) {
        self.reports.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(state: State, bytes: u64) -> Report {
        Report {
            state,
            bytes,
            total: 100,
            failure: None,
        }
    }

    #[test]
    fn a_game_that_gets_no_further_is_named_once_and_one_that_had_all_never() {
        let start = Instant::now();
        let mut states = States::default();
        states.report(1, report(State::Downloading, 10), start);
        states.report(2, report(State::Ready, 100), start);
        // A resource's files changed: 2 had the mods, whatever its game says again.
        states.reset();
        states.report(1, report(State::Downloading, 10), start);
        let players = [1, 2, 3];
        assert!(states.stuck(&players, true, start).is_empty());
        let half = start + NO_PROGRESS / 2;
        states.report(1, report(State::Downloading, 20), half);
        assert!(states.stuck(&players, true, half).is_empty());
        // 3 never said anything; 1 got further on the way.
        let late = start + NO_PROGRESS;
        assert_eq!(states.stuck(&players, true, late), [3]);
        assert!(states.stuck(&players, true, late).is_empty(), "once");
        assert_eq!(states.stuck(&[1, 2], true, half + NO_PROGRESS), [1]);
        let mut bots = States::default();
        assert!(bots.stuck(&[4], false, start).is_empty());
        assert!(bots.stuck(&[4], false, late).is_empty());
    }

    #[test]
    fn ready_and_failed_are_heard_once_per_change() {
        let start = Instant::now();
        let mut states = States::default();
        assert_eq!(states.of(7).state, State::Unknown);
        assert_eq!(
            states.report(7, report(State::Downloading, 10), start),
            None
        );
        // Too soon with no change: dropped.
        assert_eq!(
            states.report(7, report(State::Downloading, 20), start),
            None
        );
        assert_eq!(states.of(7).bytes, 10);
        let later = start + MIN_REPORT_GAP;
        assert_eq!(
            states.report(7, report(State::Ready, 100), later),
            Some(Heard::Ready)
        );
        assert_eq!(
            states.report(7, report(State::Ready, 100), later + MIN_REPORT_GAP),
            None
        );
        let refused = Report {
            failure: Some(Failure::Declined),
            ..report(State::Refused, 0)
        };
        assert_eq!(
            states.report(7, refused, later),
            Some(Heard::Failed(Failure::Declined))
        );
        states.reset();
        assert_eq!(states.of(7).state, State::Unknown);
        states.report(8, report(State::Ready, 100), start);
        states.forget(8);
        assert_eq!(states.of(8).state, State::Unknown);
    }
}
