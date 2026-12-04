//! Motion checks for each member, and what each member is sent.
//!
//! The client shows exactly the players it is sent with a pose. The server:
//!
//! - checks each member's own motion against the last accepted pose, using
//!   the server's receive time: a move faster than `MAX_SPEED` or a height
//!   outside `HEIGHT` is not stored. The owner is never corrected (its title
//!   runs its own avatar, and a correction would fight it); if its samples
//!   keep failing for `RESYNC_AFTER`, the next one is taken as a new start,
//!   because the title most likely teleported it (a load, a cutscene, a
//!   taxi);
//! - sends other players' motion only to a member whose title has reported
//!   the current world as loaded (`LOADED <epoch>`), and only for players
//!   within `INTEREST_RADIUS` of that member's own last pose. Players outside
//!   it are still listed, without motion, so the client retires their
//!   replicas.
//!
//! The limits are placeholders chosen to be generous, not values measured
//! in play; tuning them from real sessions (vehicles, aircraft, the map's
//! real height range) is server-only work.

use std::time::{Duration, Instant};

use darner_session::Transform;

/// Metres per second; faster than any vehicle should move between samples.
pub(crate) const MAX_SPEED: f32 = 150.0;
/// Height range, in metres, a pose may have.
pub(crate) const HEIGHT: std::ops::RangeInclusive<f32> = -1000.0..=10_000.0;
/// Samples arrive about every 50 ms; a shorter gap is measured as this long,
/// so a burst after a stall is not mistaken for a jump.
const MIN_INTERVAL: Duration = Duration::from_millis(50);
/// How long failing samples are refused before the next one is a new start.
pub(crate) const RESYNC_AFTER: Duration = Duration::from_secs(2);
/// The distance at which a client still shows another player (the radius
/// the client used itself before the server chose).
pub(crate) const INTEREST_RADIUS: f32 = 96.0;

#[derive(Debug, Default)]
pub(crate) struct MotionCheck {
    last: Option<(Transform, Instant)>,
    failing_since: Option<Instant>,
    /// Samples refused for this member, for diagnostics.
    pub(crate) refused: u64,
}

impl MotionCheck {
    /// Whether to store this sample. A sample without a pose (the avatar is
    /// loading or gone) is always stored, and the next pose starts afresh.
    pub(crate) fn accept(&mut self, pose: Option<Transform>, now: Instant) -> bool {
        let Some(pose) = pose else {
            *self = Self {
                refused: self.refused,
                ..Self::default()
            };
            return true;
        };
        if !HEIGHT.contains(&pose.position()[2]) {
            self.refused += 1;
            return false;
        }
        let plausible = self.last.is_none_or(|(last, at)| {
            let elapsed = now.saturating_duration_since(at).max(MIN_INTERVAL);
            distance(last, pose) <= MAX_SPEED * elapsed.as_secs_f32()
        });
        let resync = self
            .failing_since
            .is_some_and(|since| now.saturating_duration_since(since) >= RESYNC_AFTER);
        if plausible || resync {
            self.last = Some((pose, now));
            self.failing_since = None;
            true
        } else {
            self.failing_since.get_or_insert(now);
            self.refused += 1;
            false
        }
    }

    /// Forget the last pose, after the world was reset.
    pub(crate) fn restart(&mut self) {
        self.last = None;
        self.failing_since = None;
    }
}

pub(crate) fn distance(a: Transform, b: Transform) -> f32 {
    let [x, y, z] = a.position();
    let [bx, by, bz] = b.position();
    ((x - bx).powi(2) + (y - by).powi(2) + (z - bz).powi(2)).sqrt()
}

/// Whether a member at `viewer` is sent the motion of a player at `other`.
pub(crate) fn within_interest(viewer: Transform, other: Transform) -> bool {
    distance(viewer, other) <= INTEREST_RADIUS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, z: f32) -> Option<Transform> {
        Some(Transform::new([x, 0.0, z], 0.0).expect("finite pose"))
    }

    #[test]
    fn walking_and_driving_pass_and_a_jump_is_refused() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut check = MotionCheck::default();
        assert!(check.accept(at(0.0, 0.0), start));
        assert!(check.accept(at(5.0, 0.0), start + second));
        assert!(check.accept(at(100.0, 0.0), start + second * 2));
        assert!(!check.accept(at(1000.0, 0.0), start + second * 3));
        assert_eq!(check.refused, 1);
        // The next plausible sample is measured from the last accepted one.
        assert!(check.accept(at(110.0, 0.0), start + second * 3));
    }

    #[test]
    fn a_teleport_is_accepted_after_the_resync_time_or_a_reload() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(check.accept(at(0.0, 0.0), start));
        assert!(!check.accept(at(5000.0, 0.0), start + Duration::from_millis(50)));
        assert!(!check.accept(at(5000.0, 0.0), start + Duration::from_secs(1)));
        assert!(check.accept(at(5000.0, 0.0), start + RESYNC_AFTER + Duration::from_millis(50)));
        assert!(check.accept(at(5001.0, 0.0), start + RESYNC_AFTER + Duration::from_millis(100)));

        assert!(check.accept(None, start + Duration::from_secs(5)));
        assert!(check.accept(at(-3000.0, 0.0), start + Duration::from_secs(5)));
    }

    #[test]
    fn heights_outside_the_map_are_never_stored() {
        let start = Instant::now();
        let mut check = MotionCheck::default();
        assert!(!check.accept(at(0.0, -5000.0), start));
        assert!(!check.accept(at(0.0, 20_000.0), start + RESYNC_AFTER * 2));
        assert!(check.accept(at(0.0, 300.0), start + RESYNC_AFTER * 3));
    }

    #[test]
    fn interest_is_a_sphere_around_the_viewer() {
        let viewer = at(0.0, 0.0).expect("pose");
        assert!(within_interest(viewer, at(INTEREST_RADIUS, 0.0).expect("pose")));
        assert!(!within_interest(viewer, at(60.0, 80.0).expect("pose")));
    }
}
