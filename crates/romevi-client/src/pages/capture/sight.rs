// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the player is at the game: its window is in front, and no loading screen of a join is
//! over it. A recording takes nothing while they are not ([`at_the_game`]): what they do or say in
//! another window is not the server's.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long one input poll counts: the next comes with the next frame.
const COUNTS_FOR: Duration = Duration::from_millis(500);

/// The moment the polls' times count from.
static START: OnceLock<Instant> = OnceLock::new();
/// When the last poll that found the player at the game was, in nanoseconds after [`START`] and one
/// more; 0 when the last one found them elsewhere. The title's audio thread asks too, so no lock.
static LAST: AtomicU64 = AtomicU64::new(0);

/// Nanoseconds from [`START`] to `at`.
fn nanos(at: Instant) -> u64 {
    let start = *START.get_or_init(|| at);
    u64::try_from(at.saturating_duration_since(start).as_nanos()).unwrap_or(u64::MAX - 1)
}

/// An input poll at `now` found the player at the game, or not (then nothing counts any more).
pub(crate) fn polled(at_the_game: bool, now: Instant) {
    let last = if at_the_game { nanos(now) + 1 } else { 0 };
    LAST.store(last, Ordering::Release);
}

/// Whether the player is at the game at `now`.
pub(crate) fn at_the_game(now: Instant) -> bool {
    let last = LAST.load(Ordering::Acquire);
    let since = nanos(now).saturating_sub(last.saturating_sub(1));
    last != 0 && u128::from(since) < COUNTS_FOR.as_nanos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::PoisonError;

    #[test]
    fn a_player_in_another_window_is_not_at_the_game() {
        let _alone = crate::pages::permissions::tests::ALONE
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let start = Instant::now();
        polled(true, start);
        assert!(at_the_game(start));
        assert!(!at_the_game(start + COUNTS_FOR), "no poll for a while");
        polled(false, start);
        assert!(!at_the_game(start), "another window at once");
    }
}
