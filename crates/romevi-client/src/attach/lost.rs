// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's script thread failed its frame: what the frame driver does next. The game may
//! end the thread itself (it is then gone, `script::Error::Lost`): a fresh one is started at the
//! next frame, as after a switch. One lost again and again within a short while
//! (`romevi_game::script::tick_failures`), or any other failure, ends ROME VI's part of the game,
//! as a frame that keeps panicking does: never a world that silently no longer moves. A rule
//! without the game: the time is an argument.

use std::time::Instant;

use romevi_game::script::Error;
use romevi_game::script::tick_failures::{TickFailures, Verdict};

/// What follows a failed frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// The thread is gone: start a fresh one next frame. `recent` threads were lost within the
    /// window, this one counted.
    StartAgain { recent: usize },
    /// The framework cannot run its frame: its part of the game ends.
    End,
}

/// The framework's frame failed at `now` with `error`; `failures` keeps the recent losses.
pub(super) fn after(error: &Error, failures: &mut TickFailures, now: Instant) -> Next {
    if *error != Error::Lost {
        return Next::End;
    }
    match failures.failed(now) {
        Verdict::Retry { recent } => Next::StartAgain { recent },
        Verdict::GiveUp => Next::End,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_game::script::tick_failures::{FAILURE_LIMIT, FAILURE_WINDOW};
    use std::time::Duration;

    #[test]
    fn a_thread_lost_once_is_started_again() {
        let mut failures = TickFailures::new();
        assert_eq!(
            after(&Error::Lost, &mut failures, Instant::now()),
            Next::StartAgain { recent: 1 }
        );
    }

    #[test]
    fn a_thread_lost_at_the_limit_within_the_window_ends_the_session() {
        let start = Instant::now();
        let mut failures = TickFailures::new();
        for count in 1..FAILURE_LIMIT {
            let now = start + Duration::from_millis(count as u64);
            assert_eq!(
                after(&Error::Lost, &mut failures, now),
                Next::StartAgain { recent: count }
            );
        }
        let now = start + Duration::from_millis(FAILURE_LIMIT as u64);
        assert_eq!(after(&Error::Lost, &mut failures, now), Next::End);
    }

    #[test]
    fn threads_lost_further_apart_than_the_window_are_always_started_again() {
        let start = Instant::now();
        let mut failures = TickFailures::new();
        for count in 0..FAILURE_LIMIT as u32 * 2 {
            let now = start + FAILURE_WINDOW * count;
            assert_eq!(
                after(&Error::Lost, &mut failures, now),
                Next::StartAgain { recent: 1 }
            );
        }
    }

    #[test]
    fn any_other_failure_ends_at_once() {
        let mut failures = TickFailures::new();
        for error in [Error::Scope, Error::NoHost] {
            assert_eq!(after(&error, &mut failures, Instant::now()), Next::End);
        }
    }
}
