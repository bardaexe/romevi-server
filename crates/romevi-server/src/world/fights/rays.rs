// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's latest shots as rays: what a blast their game reports may be put to.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::{MAX_RANGE, distance};

/// How long a shot counts: fuel or a car it set off may burn a while before it explodes.
pub(crate) const RAY_LIFE: Duration = Duration::from_secs(10);
/// Rays kept for a player; the oldest goes first.
const RAYS: usize = 64;

/// A shot's line: where it left, and its direction of length 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ray {
    from: [f32; 3],
    along: [f32; 3],
    at: Instant,
}

/// The shots of the last [`RAY_LIFE`], the newest last.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rays(VecDeque<Ray>);

impl Rays {
    /// Keep a shot from `from` in `direction` at `now`; one that is no line is left out.
    pub(crate) fn push(&mut self, from: [f32; 3], direction: [f32; 3], now: Instant) {
        let length = distance(direction, [0.0; 3]);
        if !from.iter().all(|c| c.is_finite()) || !length.is_normal() {
            return;
        }
        if self.0.len() == RAYS {
            self.0.pop_front();
        }
        self.0.push_back(Ray {
            from,
            along: direction.map(|c| c / length),
            at: now,
        });
    }

    /// Whether a shot kept at `now` passed within `reach` of `point`, no farther than a weapon
    /// reaches.
    pub(crate) fn passed(&self, point: [f32; 3], reach: f32, now: Instant) -> bool {
        self.0
            .iter()
            .filter(|ray| now.saturating_duration_since(ray.at) < RAY_LIFE)
            .any(|ray| {
                let along: f32 = (0..3)
                    .map(|i| (point[i] - ray.from[i]) * ray.along[i])
                    .sum::<f32>()
                    .clamp(0.0, MAX_RANGE);
                let nearest = std::array::from_fn(|i| ray.from[i] + ray.along[i] * along);
                distance(point, nearest) <= reach
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_passes_near_a_point_on_its_line_for_a_while() {
        let start = Instant::now();
        let mut rays = Rays::default();
        rays.push([0.0; 3], [0.0; 3], start);
        rays.push([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], start);
        assert!(rays.0.is_empty(), "no line");
        rays.push([0.0; 3], [2.0, 0.0, 0.0], start);
        assert!(rays.passed([300.0, 4.0, 0.0], 5.0, start));
        assert!(!rays.passed([300.0, 6.0, 0.0], 5.0, start), "beside it");
        assert!(!rays.passed([-20.0, 0.0, 0.0], 5.0, start), "behind it");
        assert!(!rays.passed([MAX_RANGE + 6.0, 0.0, 0.0], 5.0, start));
        assert!(!rays.passed([300.0, 0.0, 0.0], 5.0, start + RAY_LIFE));
        // Only the newest are kept.
        for _ in 0..RAYS {
            rays.push([0.0; 3], [0.0, 1.0, 0.0], start);
        }
        assert!(!rays.passed([300.0, 0.0, 0.0], 5.0, start));
    }
}
