// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The objects of each model near the player, for the interactions on models: read from the
//! game's object pool ([`romevi_game::map_objects`]) while a resource has such an interaction.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_game::image::Image;
use romevi_game::map_objects;

/// How often the object pool is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How far around the player, in metres: the widest interaction and a long offset.
const NEAR: f32 = 20.0;

/// An object: where it is and where its front points (radians from the world's x axis).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    position: [f32; 3],
    heading: f32,
}

impl Placed {
    /// `offset` (right, front, up) from the object, in the world.
    fn plus(&self, [right, front, up]: [f32; 3]) -> [f32; 3] {
        let (sin, cos) = self.heading.sin_cos();
        let [x, y, z] = self.position;
        [
            x + right * sin + front * cos,
            y - right * cos + front * sin,
            z + up,
        ]
    }
}

/// The objects near the player, by model.
#[derive(Default)]
pub(crate) struct Models {
    looked: Option<Instant>,
    objects: BTreeMap<u64, Vec<Placed>>,
}

impl Models {
    /// Look at the objects around `player`, when it is time. A pool the game changed meanwhile
    /// leaves what the last look found; one that is not as expected gives nothing.
    pub(crate) fn look(&mut self, image: &Image, player: Option<[f32; 3]>, now: Instant) {
        let due = self
            .looked
            .is_none_or(|then| now.saturating_duration_since(then) >= LOOK_EVERY);
        let Some(player) = player else {
            self.forget();
            return;
        };
        if !due || !map_objects::supported(image) {
            return;
        }
        self.looked = Some(now);
        let seen = match map_objects::near(image, map_objects::table(image.base), player, NEAR) {
            Ok(seen) => seen,
            Err(romevi_game::pools::Untrusted::Changed) => return,
            Err(_) => Vec::new(),
        };
        self.objects.clear();
        for object in seen {
            if let Some(model) = map_objects::model_key(image, object.archetype) {
                self.objects.entry(model).or_default().push(Placed {
                    position: object.position,
                    heading: object.heading,
                });
            }
        }
    }

    /// Nothing is on a model any more.
    pub(crate) fn forget(&mut self) {
        self.looked = None;
        self.objects.clear();
    }

    /// Of `model`'s objects, the place `offset` from the one where that is nearest `player`.
    pub(crate) fn nearest(
        &self,
        model: u64,
        offset: [f32; 3],
        player: [f32; 3],
    ) -> Option<[f32; 3]> {
        let far = |at: &[f32; 3]| (0..3).map(|i| (at[i] - player[i]).powi(2)).sum::<f32>();
        self.objects
            .get(&model)?
            .iter()
            .map(|object| object.plus(offset))
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn the_nearest_object_is_by_where_its_prompt_is() {
        let mut models = Models::default();
        let placed = |x, heading| Placed {
            position: [x, 0.0, 0.0],
            heading,
        };
        // Two tills back to back: the first's front is north, the second's south.
        models
            .objects
            .insert(7, vec![placed(0.0, FRAC_PI_2), placed(0.0, -FRAC_PI_2)]);
        let front = [0.0, 1.0, 0.5];
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.001);
        let at = |y| models.nearest(7, front, [0.0, y, 0.0]).unwrap();
        assert!(near(at(2.0), [0.0, 1.0, 0.5]));
        assert!(near(at(-2.0), [0.0, -1.0, 0.5]));
        // Right of one that faces north is east.
        let right = placed(5.0, FRAC_PI_2).plus([1.0, 0.0, 0.0]);
        assert!(near(right, [6.0, 0.0, 0.0]), "{right:?}");
        assert_eq!(models.nearest(8, front, [0.0; 3]), None);
    }
}
