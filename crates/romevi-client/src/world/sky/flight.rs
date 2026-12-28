// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The ways of the camera a resource holds over the sky: how it stands over a place, and how it goes
//! from one view to another. Numbers alone.

use std::f32::consts::{PI, TAU};
use std::time::{Duration, Instant};

use romevi_session::sky::Over;

/// The field of view over the map, in degrees.
const FIELD_OF_VIEW: f32 = 50.0;
/// The most it looks down, in degrees: at 90 the picture has no way up.
const STEEPEST: f32 = 89.5;

/// What a camera sees from where: angles in radians, the field of view in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub(super) at: [f32; 3],
    pub(super) pitch: f32,
    pub(super) heading: f32,
    pub(super) fov: f32,
}

/// `from` on its way to `to`, at `share` of it.
fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// The same for a heading, the shorter way round.
fn turned(from: f32, to: f32, share: f32) -> f32 {
    let apart = (to - from + PI).rem_euclid(TAU) - PI;
    from + apart * share
}

/// The share of a way that is behind the camera after `share` of its time: slow, fast, slow.
fn eased(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

impl View {
    /// Over `place` as `over` says, the place in the middle of the picture.
    pub(super) fn over(place: [f32; 3], over: &Over) -> Self {
        let down = over.angle.min(STEEPEST).to_radians();
        let heading = over.heading.to_radians();
        let back = over.height / down.tan();
        let [x, y, z] = place;
        Self {
            at: [
                x + heading.sin() * back,
                y - heading.cos() * back,
                z + over.height,
            ],
            pitch: -down,
            heading,
            fov: FIELD_OF_VIEW,
        }
    }

    /// This view on its way to `to`, after `share` of the way's time.
    pub(super) fn toward(self, to: Self, share: f32) -> Self {
        let share = eased(share);
        let axis = |index: usize| between(self.at[index], to.at[index], share);
        Self {
            at: [axis(0), axis(1), axis(2)],
            pitch: between(self.pitch, to.pitch, share),
            heading: turned(self.heading, to.heading, share),
            fov: between(self.fov, to.fov, share),
        }
    }
}

/// A way from one view to another, in time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Flight {
    pub(super) from: View,
    pub(super) to: View,
    pub(super) since: Instant,
    pub(super) takes: Duration,
}

impl Flight {
    /// How much of its time has passed at `now`: 1 once it is there.
    pub(super) fn share(&self, now: Instant) -> f32 {
        let passed = now.saturating_duration_since(self.since).as_secs_f32();
        let takes = self.takes.as_secs_f32();
        if passed >= takes { 1.0 } else { passed / takes }
    }

    pub(super) fn view(&self, now: Instant) -> View {
        self.from.toward(self.to, self.share(now))
    }

    pub(super) fn is_over(&self, now: Instant) -> bool {
        self.share(now) >= 1.0
    }
}

/// How far apart two places are on the map, in metres.
pub(super) fn apart(one: [f32; 3], other: [f32; 3]) -> f32 {
    (one[0] - other[0]).hypot(one[1] - other[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: [f32; 3] = [100.0, 200.0, 10.0];

    fn over(angle: f32, heading: f32) -> Over {
        Over {
            at: None,
            height: 400.0,
            angle,
            heading,
            ms: 1000,
        }
    }

    #[test]
    fn a_camera_at_a_slant_stands_back_from_its_place() {
        let north = View::over(PLACE, &over(45.0, 0.0));
        assert!((north.at[0] - 100.0).abs() < 0.01);
        assert!((north.at[1] + 200.0).abs() < 0.01, "{north:?}");
        assert_eq!(north.at[2], 410.0);
        // Looking the way a heading of 90 looks (west), it stands to the east.
        let west = View::over(PLACE, &over(45.0, 90.0));
        assert!((west.at[0] - 500.0).abs() < 0.01, "{west:?}");
        let down = View::over(PLACE, &over(90.0, 0.0));
        assert!(apart(down.at, PLACE) < 5.0);
    }

    #[test]
    fn a_way_begins_and_ends_at_its_views_and_turns_the_shorter_way() {
        let start = Instant::now();
        let from = View::over(PLACE, &over(90.0, 350.0));
        let to = View::over([0.0; 3], &over(60.0, 10.0));
        let flight = Flight {
            from,
            to,
            since: start,
            takes: Duration::from_secs(2),
        };
        assert_eq!(flight.view(start), from);
        let half = flight.view(start + Duration::from_secs(1));
        assert!((half.heading.to_degrees() - 360.0).abs() < 0.01);
        assert!(!flight.is_over(start + Duration::from_secs(1)));
        let end = flight.view(start + Duration::from_secs(3));
        assert!(flight.is_over(start + Duration::from_secs(3)));
        assert!(apart(end.at, to.at) < 0.01);
    }
}
