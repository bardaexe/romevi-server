// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A screen the player uses (a claim with `use`): the visit as the framework follows it, plain
//! state with the time passed in.
//!
//! A visit opens when a used claim's target is **shown** (not when it was missed: then the
//! game's own menu is on the glass and must work), and closes when that target is no longer
//! shown, or when the player stands farther than [`USE_FAR`] from the prop for [`USE_FAR_FOR`]
//! (a backstop for a visit the game ended without letting its target go; none opens from there
//! either). While it is open the server is told so again every [`TOLD_EVERY`]: it ends a visit it
//! hears nothing of. While it is open the
//! claim's actions are the page's, unless the input is not the game's (its menu, a page with the
//! keyboard); the presses of the first [`FIRST_PRESS_QUIET`] are not the page's (the press that
//! started the visit).

use std::time::Duration;

/// How far from the prop the player may stand during a visit, in metres.
pub(super) const USE_FAR: f32 = 5.0;
/// How long the player may stand that far before the visit counts as over.
pub(super) const USE_FAR_FOR: Duration = Duration::from_secs(3);
/// How often the server is told that an open visit goes on: a third of the time it waits for it.
pub(super) const TOLD_EVERY: Duration = Duration::from_secs(5);
/// How long after a visit opens the held actions' presses are not the page's.
pub(super) const FIRST_PRESS_QUIET: Duration = Duration::from_millis(500);

/// A used claim's target shown now: which target, the DUI and its resource, the prop.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Up {
    pub(super) target: i32,
    pub(super) dui: u32,
    pub(super) resource: String,
    pub(super) model: u64,
    pub(super) position: [f32; 3],
}

/// The open visit.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Visit {
    pub(super) up: Up,
    since: Duration,
    told: Duration,
    far_since: Option<Duration>,
}

/// What changed, for the server.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Change {
    Opened(Up),
    /// It goes on, said again.
    Still(Up),
    Closed(Up),
}

/// The visit followed now.
#[derive(Debug, Default)]
pub(super) struct Visits {
    open: Option<Visit>,
}

/// The distance between two places.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

impl Visits {
    /// One frame: the used target shown now (`up`) and where the player is. What changed.
    pub(super) fn step(
        &mut self,
        now: Duration,
        up: Option<Up>,
        player: Option<[f32; 3]>,
    ) -> Option<Change> {
        if let Some(visit) = &mut self.open {
            let same = up.as_ref().is_some_and(|up| up.target == visit.up.target);
            let far = player.is_some_and(|at| distance(at, visit.up.position) > USE_FAR);
            visit.far_since = far.then(|| visit.far_since.unwrap_or(now));
            let walked = visit
                .far_since
                .is_some_and(|since| now.saturating_sub(since) >= USE_FAR_FOR);
            if same && !walked {
                let due = now.saturating_sub(visit.told) >= TOLD_EVERY;
                return due.then(|| {
                    visit.told = now;
                    Change::Still(visit.up.clone())
                });
            }
            return self.open.take().map(|visit| Change::Closed(visit.up));
        }
        let near = |up: &Up| player.is_some_and(|at| distance(at, up.position) <= USE_FAR);
        let up = up.filter(near)?;
        self.open = Some(Visit {
            up: up.clone(),
            since: now,
            told: now,
            far_since: None,
        });
        Some(Change::Opened(up))
    }

    /// The open visit.
    pub(super) fn open(&self) -> Option<&Visit> {
        self.open.as_ref()
    }

    /// The target of the open visit.
    pub(super) fn target(&self) -> Option<i32> {
        self.open.as_ref().map(|visit| visit.up.target)
    }

    /// Whether the claim's actions are held this frame: a visit is open and the input is the
    /// game's.
    pub(super) fn holds(&self, input_blocked: bool) -> bool {
        self.open.is_some() && !input_blocked
    }

    /// Whether the presses of this frame are the page's.
    pub(super) fn delivers(&self, now: Duration) -> bool {
        self.open
            .as_ref()
            .is_some_and(|visit| now.saturating_sub(visit.since) >= FIRST_PRESS_QUIET)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(target: i32) -> Up {
        Up {
            target,
            dui: 1,
            resource: "bank".into(),
            model: 0x1111_2222_3333_4444,
            position: [0.0, 0.0, 0.0],
        }
    }

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    const NEAR: Option<[f32; 3]> = Some([1.0, 0.0, 0.0]);
    const FAR: Option<[f32; 3]> = Some([USE_FAR + 1.0, 0.0, 0.0]);

    #[test]
    fn a_visit_opens_on_a_shown_used_target_and_closes_when_it_goes() {
        let mut visits = Visits::default();
        assert_eq!(visits.step(at(0), None, NEAR), None);
        assert_eq!(
            visits.step(at(0), Some(up(7)), NEAR),
            Some(Change::Opened(up(7)))
        );
        assert_eq!(visits.step(at(16), Some(up(7)), NEAR), None);
        assert!(visits.holds(false) && !visits.holds(true));
        assert_eq!(visits.step(at(32), None, NEAR), Some(Change::Closed(up(7))));
        assert!(visits.open().is_none() && !visits.holds(false));
    }

    #[test]
    fn another_target_closes_the_visit_and_opens_its_own_next() {
        let mut visits = Visits::default();
        visits.step(at(0), Some(up(7)), NEAR);
        assert_eq!(
            visits.step(at(1), Some(up(8)), NEAR),
            Some(Change::Closed(up(7)))
        );
        assert_eq!(
            visits.step(at(2), Some(up(8)), NEAR),
            Some(Change::Opened(up(8)))
        );
    }

    #[test]
    fn walking_away_long_enough_ends_the_visit() {
        let mut visits = Visits::default();
        visits.step(at(0), Some(up(7)), NEAR);
        assert_eq!(visits.step(at(100), Some(up(7)), FAR), None);
        // Back near in time: it goes on, and the time far starts over.
        assert_eq!(visits.step(at(200), Some(up(7)), NEAR), None);
        assert_eq!(visits.step(at(300), Some(up(7)), FAR), None);
        let late = at(300) + USE_FAR_FOR;
        assert_eq!(
            visits.step(late, Some(up(7)), FAR),
            Some(Change::Closed(up(7)))
        );
        // Still up, but no visit opens from there, nor before it is known where the player is.
        assert_eq!(visits.step(late, Some(up(7)), FAR), None);
        assert_eq!(visits.step(late, Some(up(7)), None), None);
        assert!(visits.open().is_none());
        // Not known for a while during a visit: not far.
        visits.step(late, Some(up(7)), NEAR);
        assert_eq!(visits.step(late + USE_FAR_FOR, Some(up(7)), None), None);
    }

    #[test]
    fn an_open_visit_is_said_again_now_and_then() {
        let mut visits = Visits::default();
        visits.step(at(0), Some(up(7)), NEAR);
        assert_eq!(visits.step(at(4_999), Some(up(7)), NEAR), None);
        let still = Some(Change::Still(up(7)));
        assert_eq!(visits.step(TOLD_EVERY, Some(up(7)), NEAR), still);
        assert_eq!(visits.step(TOLD_EVERY, Some(up(7)), NEAR), None);
        assert_eq!(visits.step(TOLD_EVERY * 2, Some(up(7)), NEAR), still);
    }

    #[test]
    fn the_first_presses_of_a_visit_are_not_the_page_s() {
        let mut visits = Visits::default();
        assert!(!visits.delivers(at(0)));
        visits.step(at(1000), Some(up(7)), NEAR);
        assert!(!visits.delivers(at(1000)));
        assert!(visits.delivers(at(1000) + FIRST_PRESS_QUIET));
    }
}
