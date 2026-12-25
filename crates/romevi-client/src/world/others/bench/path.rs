// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the made-up player truly is at any moment.

use romevi_session::{Action, Gait, Transform};

/// Seconds between two kept places.
const STEP: f32 = 0.001;
/// How fast a player's speed changes, in metres a second squared.
const PICK_UP: f32 = 14.0;
/// How often the recorder's columns are: time, place and heading.
const FIRST_COLUMN: usize = 3;

/// A stretch of movement: how long, how fast, turning how fast (radians a second).
pub(super) type Stretch = (f32, f32, f32);

/// A moment of the true movement.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Place {
    pub at: [f32; 3],
    /// Radians, the game's: 0 north, growing to the west.
    pub heading: f32,
    pub velocity: [f32; 3],
}

impl Place {
    pub(super) fn speed(&self) -> f32 {
        self.velocity[0].hypot(self.velocity[1])
    }

    /// The sample a game sends of it.
    pub(super) fn sample(&self) -> Transform {
        Transform::new(self.at, self.heading)
            .and_then(|pose| {
                pose.with_action(Action {
                    velocity: self.velocity,
                    gait: Gait::of_velocity(self.velocity),
                    flags: 0,
                })
            })
            .expect("a place on the map")
    }
}

/// The whole movement, a place every [`STEP`].
pub(super) struct Path {
    places: Vec<Place>,
    /// How much the ground rises, in metres a metre east and north.
    slope: [f32; 2],
    jumps: bool,
}

/// How much higher this game finds the ground than the player's game had them stand (seen in the
/// game: 2 cm).
const GROUND_OFF: f32 = 0.02;

impl Path {
    /// Made of `stretches`, starting at the middle of the map facing `heading`.
    pub(super) fn made(heading: f32, stretches: &[Stretch]) -> Self {
        let mut now = Place {
            heading,
            ..Place::default()
        };
        let (mut speed, mut places) = (0.0f32, Vec::new());
        for &(seconds, wanted, turning) in stretches {
            for _ in 0..(seconds / STEP) as usize {
                speed += (wanted - speed).clamp(-PICK_UP * STEP, PICK_UP * STEP);
                now.heading = (now.heading + turning * STEP).rem_euclid(std::f32::consts::TAU);
                now.velocity = [-now.heading.sin() * speed, now.heading.cos() * speed, 0.0];
                now.at = std::array::from_fn(|k| now.at[k] + now.velocity[k] * STEP);
                places.push(now);
            }
        }
        Self {
            places,
            slope: [0.0; 2],
            jumps: false,
        }
    }

    /// The same movement lifted by jumps: one of `seconds` rising `height` every `every` seconds.
    pub(super) fn jumping(mut self, every: f32, seconds: f32, height: f32) -> Self {
        self.jumps = true;
        for (n, place) in self.places.iter_mut().enumerate() {
            let t = (n as f32 * STEP).rem_euclid(every) / seconds;
            if t < 1.0 {
                place.at[2] = 4.0 * height * t * (1.0 - t);
                place.velocity[2] = 4.0 * height * (1.0 - 2.0 * t) / seconds;
            }
        }
        self
    }

    /// The same movement over ground that rises `slope` metres a metre east and north.
    pub(super) fn over(mut self, slope: [f32; 2]) -> Self {
        self.slope = slope;
        for place in &mut self.places {
            place.at[2] += place.at[0] * slope[0] + place.at[1] * slope[1];
            place.velocity[2] += place.velocity[0] * slope[0] + place.velocity[1] * slope[1];
        }
        self
    }

    /// The height this game finds the ground at under `at`.
    pub(super) fn ground(&self, at: [f32; 3]) -> f32 {
        at[0] * self.slope[0] + at[1] * self.slope[1] + GROUND_OFF
    }

    /// What a flight recorder's file wanted of player `id`, placements far off left out.
    pub(super) fn recorded(text: &str, id: &str) -> Self {
        let rows: Vec<[f32; 5]> = text
            .lines()
            .map(|line| line.split(',').collect::<Vec<_>>())
            .filter(|row| row.len() > FIRST_COLUMN + 3 && row[1] == "player" && row[2] == id)
            .filter_map(|row| {
                let number = |n: usize| row[n].parse::<f32>().ok();
                Some([number(0)?, number(3)?, number(4)?, number(5)?, number(6)?])
            })
            .collect();
        let mut places = Vec::new();
        for pair in rows.windows(2) {
            let ([from, ..], [to, ..]) = (pair[0], pair[1]);
            let seconds = to - from;
            if seconds <= 0.0 {
                continue;
            }
            let velocity = std::array::from_fn(|k| (pair[1][k + 1] - pair[0][k + 1]) / seconds);
            for n in 0..(seconds / STEP) as usize {
                let t = n as f32 * STEP;
                places.push(Place {
                    at: std::array::from_fn(|k| pair[0][k + 1] + velocity[k] * t),
                    heading: pair[0][4],
                    velocity,
                });
            }
        }
        Self {
            places,
            slope: [0.0; 2],
            jumps: false,
        }
    }

    /// Whether the player leaves the ground.
    pub(super) fn jumps(&self) -> bool {
        self.jumps
    }

    pub(super) fn seconds(&self) -> f32 {
        self.places.len() as f32 * STEP
    }

    /// Where the player is at `ms`; the last place after the end.
    pub(super) fn at(&self, ms: f64) -> Place {
        let index = (ms.max(0.0) as usize).min(self.places.len() - 1);
        self.places[index]
    }
}
