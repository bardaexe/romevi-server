// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the ROME VI portal can be reached, asked of the launcher before the game takes its
//! seat back: nobody comes on a server while the portal is down. The launcher is asked on a
//! thread of its own, so a busy one holds the way back up for [`ANSWER_WAIT`] at most. Only its
//! word that the portal cannot be reached counts: no answer in time, an older launcher that does
//! not know the question and any other failure let the game go on.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::net::reconnect::Unreachable;
use crate::platform::launcher::{Error, Link, Request};

/// How long the launcher's answer is waited for, once for each time it is asked: longer than the
/// launcher takes to find that the portal does not answer (5 s).
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// What the launcher's answer says keeps the game away, if anything.
pub(super) fn heard(answer: &Result<serde_json::Value, Error>) -> Option<Unreachable> {
    match answer {
        Err(Error::Portal { offline: true, .. }) => Some(Unreachable::Offline),
        Err(Error::Portal { .. }) => Some(Unreachable::Portal),
        _ => None,
    }
}

/// Ask the launcher; the answer comes on the channel, which closes without one when the asking
/// could not start.
pub(super) fn ask(link: &Link, counter: &AtomicU64) -> Receiver<Option<Unreachable>> {
    let (answer, answered) = mpsc::channel();
    let link = link.clone();
    let number = counter.fetch_add(1, Ordering::AcqRel) + 1;
    let started = std::thread::Builder::new()
        .name("romevi-portal".into())
        .spawn(move || {
            let _ = answer.send(heard(&link.request(number, &Request::Portal)));
        });
    if let Err(error) = started {
        tracing::warn!("the launcher was not asked about the portal: {error}");
    }
    answered
}

/// The question on the way back: one at a time, so a launcher that does not answer is waited for
/// once, not at every try.
#[derive(Default)]
pub(super) struct Portal {
    waiting: Option<Receiver<Option<Unreachable>>>,
}

impl Portal {
    /// What keeps the game away now, by the launcher's answer: to the question still
    /// open, if it came meanwhile, else to a new one (`ask`), waited for `wait` at most.
    pub(super) fn keeps_away(
        &mut self,
        ask: impl FnOnce() -> Receiver<Option<Unreachable>>,
        wait: Duration,
    ) -> Option<Unreachable> {
        let (answered, wait) = match self.waiting.take() {
            Some(open) => (open, Duration::ZERO),
            None => (ask(), wait),
        };
        match answered.recv_timeout(wait) {
            Ok(kept) => kept,
            Err(RecvTimeoutError::Timeout) => {
                self.waiting = Some(answered);
                None
            }
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A launcher that answered already.
    fn says(kept: Option<Unreachable>) -> Receiver<Option<Unreachable>> {
        let (answer, answered) = mpsc::channel();
        answer.send(kept).unwrap();
        answered
    }

    #[test]
    fn only_the_launcher_s_word_that_the_portal_is_unreachable_counts() {
        let refused = |offline| {
            heard(&Err(Error::Portal {
                words: "cannot be reached".into(),
                offline,
            }))
        };
        assert_eq!(refused(false), Some(Unreachable::Portal));
        assert_eq!(refused(true), Some(Unreachable::Offline));
        assert_eq!(heard(&Ok(serde_json::Value::Null)), None);
        // An older launcher does not know the question; one that is gone or answers nonsense.
        assert_eq!(heard(&Err(Error::Refused("unknown request".into()))), None);
        assert_eq!(heard(&Err(Error::Protocol)), None);
        assert_eq!(heard(&Err(Error::Missing)), None);
    }

    #[test]
    fn the_game_stays_away_until_the_portal_answers() {
        let mut portal = Portal::default();
        let down = Some(Unreachable::Portal);
        assert_eq!(portal.keeps_away(|| says(down), ANSWER_WAIT), down);
        assert_eq!(portal.keeps_away(|| says(down), ANSWER_WAIT), down);
        assert_eq!(portal.keeps_away(|| says(None), ANSWER_WAIT), None);
    }

    #[test]
    fn a_launcher_that_does_not_answer_lets_the_game_go_on_and_is_asked_once() {
        let mut portal = Portal::default();
        let (answer, answered) = mpsc::channel();
        assert_eq!(portal.keeps_away(|| answered, Duration::ZERO), None);
        // Still open: not asked again, and not waited for.
        assert_eq!(
            portal.keeps_away(|| panic!("asked again"), ANSWER_WAIT),
            None
        );
        // Its answer counts at the next try, then a new question is asked.
        answer.send(Some(Unreachable::Offline)).unwrap();
        assert_eq!(
            portal.keeps_away(|| panic!("asked again"), ANSWER_WAIT),
            Some(Unreachable::Offline)
        );
        assert_eq!(portal.keeps_away(|| says(None), ANSWER_WAIT), None);
        // The question could not be asked, or its thread ended without an answer.
        assert_eq!(portal.keeps_away(|| mpsc::channel().1, ANSWER_WAIT), None);
    }
}
