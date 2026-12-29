// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Nobody comes back in mid-air: a player who got their seat back is put where they were, which may be
//! up where their aircraft flew. While they are still held and nothing is shown, what is under that place
//! is looked for: with a floor, a roof, the ground or water a few metres below they stay, else they are
//! put on the first of these further down. Far up the game may not have the map below loaded, so the
//! body is taken lower, still held, until something is found; it is always looked for from the place
//! itself, so that a roof or a hill in between counts.
//!
//! [`Search`] is the rule alone; [`under`] asks the game.

use serde_json::{Value, json};

use crate::game::{Game, native};

/// How far below a person's middle something may be for them to stay where they are, in metres: they
/// stand about one above their floor, and a step or a jump more hurts nobody.
const NEAR: f32 = 4.0;
/// How high above what they stand on a person is put (their middle), in metres.
const MIDDLE: f32 = 1.0;
/// It is looked for from this far above the place, in metres: a floor may read a little higher.
const LOOK_FROM: f32 = 1.0;
/// Lower than anything of the map, in metres.
const BOTTOM: f32 = -200.0;
/// How often it is looked for, each time from half as high up.
const LOOKS: u8 = 8;

/// What a line stops at: the map and objects. Not vehicles: the one the player flew may still be there.
const FLOORS: i64 = 1 | 16;
/// What it passes: things without collision.
const PASSES: i64 = 4;
/// What a finished line test says.
const TEST_DONE: i64 = 2;

/// The height of what is under a place, as the game has it now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Under {
    /// The highest floor, roof or ground.
    pub(super) floor: Option<f32>,
    /// The water there, above the place for a diver.
    pub(super) water: Option<f32>,
}

/// What is to be done with the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Next {
    /// It is where it may be let go.
    Stay,
    /// It goes there, held, and is looked at again.
    Go([f32; 3]),
    /// Nothing was found at all.
    GiveUp,
}

/// The search under one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Search {
    place: [f32; 3],
    /// How high the body is now.
    height: f32,
    looks: u8,
}

/// Whether someone at `place` may stay there with `under` below.
pub(super) fn stands(place: [f32; 3], under: Under) -> bool {
    let swims = under.water.is_some_and(|water| water >= place[2]);
    swims || surface(place, under).is_some_and(|surface| place[2] - surface <= NEAR)
}

/// The first thing below `place`.
fn surface(place: [f32; 3], under: Under) -> Option<f32> {
    let below = |height: &f32| height.is_finite() && *height <= place[2] + LOOK_FROM;
    let heights = [under.floor, under.water];
    heights.into_iter().flatten().filter(below).reduce(f32::max)
}

impl Search {
    pub(super) fn new(place: [f32; 3]) -> Self {
        Self {
            place,
            height: place[2],
            looks: 0,
        }
    }

    pub(super) fn place(&self) -> [f32; 3] {
        self.place
    }

    /// The body rests held at its height, the map around it loaded, and `under` is what the game has
    /// below the place now.
    pub(super) fn next(&mut self, under: Under) -> Next {
        self.looks += 1;
        let [x, y, top] = self.place;
        if self.height == top && stands(self.place, under) {
            return Next::Stay;
        }
        let found = surface(self.place, under).map(|surface| surface + MIDDLE);
        if found.is_some_and(|height| (self.height - height).abs() <= NEAR) {
            return Next::Stay;
        }
        if self.looks >= LOOKS {
            return found.map_or(Next::GiveUp, |height| self.go([x, y, height]));
        }
        self.go([x, y, found.unwrap_or(self.height / 2.0)])
    }

    fn go(&mut self, to: [f32; 3]) -> Next {
        self.height = to[2];
        Next::Go(to)
    }
}

fn vector([x, y, z]: [f32; 3]) -> Value {
    json!({"x": x, "y": y, "z": z})
}

/// What the game has under `place` now, `ped` itself left out.
pub(super) fn under(game: &Game, ped: &Value, place: [f32; 3]) -> Under {
    let from = [place[0], place[1], place[2] + LOOK_FROM];
    let floors = [ground(game, from), hit(game, ped, from)];
    Under {
        floor: floors.into_iter().flatten().reduce(f32::max),
        water: height(game.call(
            native!("GET_WATER_HEIGHT"),
            &[vector(from), json!({"out": "float"})],
        )),
    }
}

/// The height a native gives beside its yes.
fn height(results: Option<Vec<Value>>) -> Option<f32> {
    let results = results?;
    let found = results.first().and_then(Value::as_bool) == Some(true);
    let height = results.get(1).and_then(Value::as_f64)? as f32;
    (found && height.is_finite()).then_some(height)
}

fn ground(game: &Game, from: [f32; 3]) -> Option<f32> {
    let outs = [
        vector(from),
        json!({"out": "float"}),
        json!({"out": "vector3"}),
    ];
    height(game.call(native!("GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD"), &outs))
}

/// The first floor on the line down from `from`.
fn hit(game: &Game, ped: &Value, from: [f32; 3]) -> Option<f32> {
    let line = [
        vector(from),
        vector([from[0], from[1], BOTTOM]),
        json!(FLOORS),
        ped.clone(),
        json!(PASSES),
    ];
    let test = game
        .int(
            native!("START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE"),
            &line,
        )
        .filter(|test| *test > 0)?;
    let outs = [
        json!(test),
        json!({"out": "bool"}),
        json!({"out": "vector3"}),
        json!({"out": "vector3"}),
        json!({"out": "entity"}),
        json!(false),
    ];
    let results = game.call(native!("GET_SHAPE_TEST_RESULT"), &outs)?;
    let done = results.first().and_then(Value::as_i64) == Some(TEST_DONE);
    let hit = results.get(1).and_then(Value::as_bool) == Some(true);
    let at = results.get(2).and_then(crate::game::calls::vector)?;
    (done && hit).then_some(at[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIGH: [f32; 3] = [10.0, 20.0, 800.0];
    const NOTHING: Under = Under {
        floor: None,
        water: None,
    };

    fn floor(height: f32) -> Under {
        Under {
            floor: Some(height),
            ..NOTHING
        }
    }

    fn water(height: f32) -> Under {
        Under {
            water: Some(height),
            ..NOTHING
        }
    }

    #[test]
    fn who_stands_on_a_floor_high_up_stays_on_it() {
        // A roof, a floor of a tower, a floor that reads a little too high, a jump.
        for below in [1.0, 0.9, -0.5, 3.5] {
            let under = floor(HIGH[2] - below);
            assert!(stands(HIGH, under));
            assert_eq!(Search::new(HIGH).next(under), Next::Stay);
        }
    }

    #[test]
    fn who_was_in_the_air_is_put_on_the_first_thing_below() {
        let mut search = Search::new(HIGH);
        let ground_and_sea = Under {
            floor: Some(62.0),
            water: Some(0.0),
        };
        assert!(!stands(HIGH, ground_and_sea));
        assert_eq!(search.next(ground_and_sea), Next::Go([10.0, 20.0, 63.0]));
        // Loaded there: a roof above that ground shows only now.
        assert_eq!(search.next(floor(90.0)), Next::Go([10.0, 20.0, 91.0]));
        assert_eq!(search.next(floor(90.0)), Next::Stay);
    }

    #[test]
    fn over_the_sea_it_is_the_water_and_a_diver_stays_where_they_dive() {
        let sea = Under {
            floor: Some(-60.0),
            water: Some(0.5),
        };
        assert_eq!(Search::new(HIGH).next(sea), Next::Go([10.0, 20.0, 1.5]));
        let diving = [10.0, 20.0, -25.0];
        assert!(stands(diving, sea));
        assert_eq!(Search::new(diving).next(sea), Next::Stay);
        assert!(stands([0.0, 0.0, 0.2], water(0.5)));
    }

    #[test]
    fn a_map_that_is_not_loaded_below_is_looked_for_from_lower_and_not_for_ever() {
        let mut search = Search::new(HIGH);
        assert_eq!(search.next(NOTHING), Next::Go([10.0, 20.0, 400.0]));
        assert_eq!(search.next(NOTHING), Next::Go([10.0, 20.0, 200.0]));
        // A hill higher than the body is now: up onto it.
        assert_eq!(search.next(floor(320.0)), Next::Go([10.0, 20.0, 321.0]));
        assert_eq!(search.next(floor(320.0)), Next::Stay);
        let mut nowhere = Search::new(HIGH);
        let steps: Vec<Next> = (0..LOOKS).map(|_| nowhere.next(NOTHING)).collect();
        assert_eq!(steps.last(), Some(&Next::GiveUp));
        assert!(
            steps[..steps.len() - 1]
                .iter()
                .all(|step| matches!(step, Next::Go(_)))
        );
    }
}
