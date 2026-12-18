// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each player's game last said about the running resources' assets (`assets.state`), and
//! when a change is one the resources hear (`Assets.OnReady`, `Assets.OnFailed`).

use romevi_session::assets::state::{Failure, Report, State};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The least time between two reports of one game that keep the same state: more often, the
/// newer is dropped (a game sends one a second while downloading).
const MIN_REPORT_GAP: Duration = Duration::from_millis(250);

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

    /// The player left.
    pub(crate) fn forget(&mut self, player: u64) {
        self.reports.remove(&player);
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
