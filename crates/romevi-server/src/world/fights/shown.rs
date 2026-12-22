// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapons a player's game showed in their hand lately: a shot is with one of them.
//!
//! A game reports the weapon in hand with every pose and its shots apart from them, so a shot may
//! come before the pose that shows its weapon. The first shots with a weapon not shown yet are
//! taken without a wait, for [`AHEAD`]; by then the pose is there.
use std::time::{Duration, Instant};

/// How long a weapon counts as in hand after a pose last showed it: a shot may come after the
/// player put it away.
const SHOWN_FOR: Duration = Duration::from_millis(1500);
/// How long shots may be ahead of the pose that shows their weapon.
const AHEAD: Duration = Duration::from_millis(500);
/// How long after shots began to be ahead they may be ahead anew.
const AHEAD_AGAIN: Duration = Duration::from_secs(10);
/// Weapons kept; the one not shown for longest goes first.
const KEPT: usize = 8;

/// The weapons shown lately, each with when last, and since when shots are ahead of the poses.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    weapons: Vec<(u32, Instant)>,
    ahead: Option<Instant>,
}

impl Shown {
    /// A pose showed `weapon` in hand at `now`.
    pub(crate) fn note(&mut self, weapon: u32, now: Instant) {
        self.weapons
            .retain(|(kept, at)| *kept != weapon && now.saturating_duration_since(*at) < SHOWN_FOR);
        if self.weapons.len() == KEPT {
            self.weapons.remove(0);
        }
        self.weapons.push((weapon, now));
    }

    /// Whether a shot with `weapon` at `now` is with one shown lately, or may still be ahead of
    /// the pose that shows it.
    pub(crate) fn fires(&mut self, weapon: u32, now: Instant) -> bool {
        let shown = self
            .weapons
            .iter()
            .any(|(kept, at)| *kept == weapon && now.saturating_duration_since(*at) < SHOWN_FOR);
        if shown {
            return true;
        }
        let since = |then: Instant| now.saturating_duration_since(then);
        match self.ahead {
            Some(then) if since(then) < AHEAD_AGAIN => since(then) < AHEAD,
            _ => {
                self.ahead = Some(now);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PISTOL: u32 = 1;
    const RIFLE: u32 = 2;

    #[test]
    fn a_shot_is_with_a_weapon_shown_lately() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut shown = Shown::default();
        shown.note(PISTOL, start);
        assert!(shown.fires(PISTOL, start));
        // Put away: a shot on its way still counts, for a while.
        shown.note(RIFLE, after(50));
        assert!(shown.fires(PISTOL, after(1400)));
        assert!(shown.ahead.is_none());
    }

    #[test]
    fn the_first_shots_may_be_ahead_of_the_pose() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut shown = Shown::default();
        shown.note(PISTOL, start);
        assert!(shown.fires(RIFLE, after(10)), "never kept waiting");
        assert!(shown.fires(RIFLE, after(400)));
        shown.note(RIFLE, after(450));
        assert!(shown.fires(RIFLE, after(700)));
        // One no pose ever shows is taken no longer, nor another in its place.
        let mut shown = Shown::default();
        assert!(shown.fires(RIFLE, start));
        assert!(!shown.fires(RIFLE, after(500)));
        assert!(!shown.fires(PISTOL, after(600)));
        assert!(shown.fires(RIFLE, after(10_000)));
    }
}
