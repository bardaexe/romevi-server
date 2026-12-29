// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the framework may first write a ped's health (its health and armour set, its death
//! shown). A ped the game handed over this frame (made, made again, adopted) is not written to
//! on that frame: health natives run on a ped bound a moment ago can fault, and a fault ends the
//! game. The ped is first seen, then written to on a later frame, once it has had [`SETTLE`] and
//! still exists.

use std::time::{Duration, Instant};

/// How long a newly bound ped is left before its health is written. A guess of a few frames,
/// not measured: whether it is enough needs checking in the game.
pub(crate) const SETTLE: Duration = Duration::from_millis(100);

/// The ped last looked at and when it was first seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Settling {
    seen: Option<(u128, Instant)>,
}

impl Settling {
    /// Of `ped`, who has been in the game for longer than [`SETTLE`] at `now`: their health may be written
    /// at once.
    pub(crate) fn settled(ped: u128, now: Instant) -> Self {
        let seen = now.checked_sub(SETTLE).map(|since| (ped, since));
        Self { seen }
    }

    /// Whether `ped` (`exists`: it is an entity of the game this frame) may have its health
    /// written at `now`. Look every frame: a ped not seen before starts its wait now, so another
    /// ped (made again, a new model) never counts the last one's time.
    pub(crate) fn due(&mut self, ped: u128, now: Instant, exists: bool) -> bool {
        match self.seen {
            Some((seen, since)) if seen == ped => {
                exists && now.saturating_duration_since(since) >= SETTLE
            }
            _ => {
                self.seen = Some((ped, now));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST_PED: u128 = 0x7_0000_0001;
    const SECOND_PED: u128 = 0x7_0000_0002;
    const A_MOMENT: Duration = Duration::from_millis(1);

    #[test]
    fn a_ped_bound_this_frame_is_not_written_to() {
        let mut settling = Settling::default();
        let bound = Instant::now();
        assert!(
            !settling.due(FIRST_PED, bound, true),
            "the frame it is bound"
        );
        assert!(!settling.due(FIRST_PED, bound + A_MOMENT, true));
        assert!(!settling.due(FIRST_PED, bound + SETTLE - A_MOMENT, true));
        assert!(settling.due(FIRST_PED, bound + SETTLE, true));
        assert!(
            settling.due(FIRST_PED, bound + SETTLE * 2, true),
            "and after"
        );
    }

    #[test]
    fn a_ped_that_was_there_before_is_written_to_at_once() {
        let now = Instant::now() + SETTLE;
        let mut settling = Settling::settled(FIRST_PED, now);
        assert!(settling.due(FIRST_PED, now, true));
        assert!(!settling.due(SECOND_PED, now, true));
    }

    #[test]
    fn another_ped_waits_from_when_it_is_first_seen() {
        let mut settling = Settling::default();
        let bound = Instant::now();
        assert!(!settling.due(FIRST_PED, bound, true));
        assert!(settling.due(FIRST_PED, bound + SETTLE, true));
        // Made again: the last ped's time does not count for the new one.
        assert!(!settling.due(SECOND_PED, bound + SETTLE * 3, true));
        assert!(!settling.due(SECOND_PED, bound + SETTLE * 3 + A_MOMENT, true));
        assert!(settling.due(SECOND_PED, bound + SETTLE * 4, true));
    }

    #[test]
    fn a_ped_that_is_not_in_the_game_is_never_written_to() {
        let mut settling = Settling::default();
        let bound = Instant::now();
        assert!(!settling.due(FIRST_PED, bound, false));
        assert!(!settling.due(FIRST_PED, bound + SETTLE * 10, false));
        // It turns up: its wait ran from when it was first seen.
        assert!(settling.due(FIRST_PED, bound + SETTLE * 10, true));
    }
}
