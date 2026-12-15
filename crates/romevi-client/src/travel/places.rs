//! The places fast travel knows: buildings with ways in from the street and a home somewhere
//! above, every spot measured in the game (position, and the heading in radians, the game's own
//! unit). Standing on a spot facing its saved way offers the choices of [`choices`].
//!
//! An entrance is just inside a way in, facing in. A way out is outside the home's door with its
//! back to it, or another door or lift of the building ([`Exit`]).

// The places, their spots and what leads where are from "Sprint Indoors & Hotel Fast Travel"
// 1.0.1 (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel, commit 1d09979).
//
// MIT License
//
// Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use std::f32::consts::{PI, TAU};

/// How far from a spot, on the flat, still counts as on it.
pub(crate) const RADIUS: f32 = 2.0;
/// How far above or below a spot still counts as on it.
pub(crate) const HEIGHT: f32 = 2.5;
/// How far off the saved heading still counts as facing the spot's way (about 70 degrees).
pub(crate) const FACING: f32 = 1.22;

/// A spot measured in the game: where, the heading (radians) and the name it was measured by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub at: [f32; 3],
    pub heading: f32,
    pub name: &'static str,
}

const fn spot(x: f32, y: f32, z: f32, heading: f32, name: &'static str) -> Spot {
    Spot {
        at: [x, y, z],
        heading,
        name,
    }
}

/// What a way out is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit {
    /// The home's door, or another way out of it.
    Door,
    /// A stair door: asked at most once every 30 seconds, so a stairwell asks once.
    Stairs,
    /// A lift away from the home (a sky garage): the floors, then down.
    Lift,
    /// A way out away from the home (a gym): down, then the room.
    Away,
}

/// A building.
#[derive(Debug)]
pub(crate) struct Place {
    pub name: &'static str,
    /// The ways in; the first is the main entrance.
    pub entrances: &'static [Spot],
    /// The ways out; the first is outside the home's door.
    pub exits: &'static [(Spot, Exit)],
    /// Where going down lands (facing as saved), and its label; else the main entrance.
    pub down: Option<(Spot, &'static str)>,
    /// Where going to the room lands (facing as saved); else outside the home's door.
    pub room: Option<Spot>,
    /// A second choice at the ways out, and its label.
    pub up: Option<(Spot, &'static str)>,
    /// The floors an entrance offers, lowest first, each facing as saved, with its label.
    pub floors: &'static [(Spot, &'static str)],
}

/// Which side of a place a spot is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Side {
    Entrance,
    Exit,
}

/// A spot of the table: the place, the side and its index there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Where {
    pub place: usize,
    pub side: Side,
    pub index: usize,
}

/// Where a trip can go from a spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Choice {
    pub label: &'static str,
    pub to: [f32; 3],
    pub heading: f32,
}

const ROOM: &str = "Room";
const LOBBY: &str = "Lobby";

/// The places, measured on game build 1.0.2.1.
pub(crate) static PLACES: &[Place] = &[
    // From the apartment's door, the lobby and the parking lot.
    Place {
        name: "Bayside Apartments",
        entrances: &[
            spot(-467.80, 1232.26, 3.85, 1.5, "Lobby (Front Door)"),
            spot(-481.69, 1223.68, 3.84, 5.4, "Lobby (Back Door)"),
            spot(-479.83, 1234.00, 3.84, 3.9, "Lobby (Side Door)"),
        ],
        exits: &[(
            spot(-476.02, 1231.23, 8.05, 2.3, "Apartment (Door)"),
            Exit::Door,
        )],
        down: Some((
            spot(-483.22, 1222.09, 3.83, 2.191, "Parking Lot (Landing)"),
            "Parking lot",
        )),
        room: None,
        up: Some((
            spot(-465.72, 1231.95, 3.48, 4.680, "Lobby (Landing)"),
            LOBBY,
        )),
        floors: &[],
    },
    // Down lands in the lobby by the main entrance, the room inside past its door. The room's
    // door also offers the gym; the gym's two lifts offer the lobby and the room.
    Place {
        name: "The Y Hotel",
        entrances: &[
            spot(1960.37, 1573.00, 4.54, 6.1, "Lobby (Main Entrance)"),
            spot(1893.18, 1600.34, 5.48, 4.5, "Lobby (Zenith)"),
            spot(1995.89, 1580.97, 4.54, 1.6, "Lobby (Pool)"),
        ],
        exits: &[
            (
                spot(1999.44, 1585.73, 25.72, 3.2, "Room (Door)"),
                Exit::Door,
            ),
            (
                spot(1902.62, 1593.14, 10.71, 5.635, "Gym - North (Elevator)"),
                Exit::Away,
            ),
            (
                spot(1903.51, 1582.33, 10.71, 1.864, "Gym - South (Elevator)"),
                Exit::Away,
            ),
        ],
        down: Some((
            spot(1960.37, 1568.60, 4.54, 3.329, "Lobby (Landing)"),
            LOBBY,
        )),
        room: Some(spot(2000.33, 1587.72, 25.72, 5.853, "Room (Landing)")),
        up: Some((spot(1905.50, 1582.65, 10.71, 4.521, "Gym (Landing)"), "Gym")),
        floors: &[],
    },
    // The penthouse: ways in on the street levels, the parking lift and level 6; ways out are
    // the penthouse lift, the stair doors and the sky garage lift. Up always asks which floor;
    // down lands just outside the main entrance. Levels as the lobby's sign has them (B1, L1,
    // P1-P4, L6, SG, PH); C/S = centre/side, L/R = left/right.
    Place {
        name: "Pegassi Residences",
        entrances: &[
            spot(
                -27.55,
                -939.14,
                9.67,
                5.1,
                "L1 - Main Entrance/Lobby - CL (Door)",
            ),
            spot(
                -26.77,
                -941.51,
                9.67,
                5.288,
                "L1 - Main Entrance/Lobby - CR (Door)",
            ),
            spot(
                -22.24,
                -956.90,
                9.67,
                5.151,
                "L1 - Main Entrance/Lobby - SR (Door)",
            ),
            spot(
                -30.29,
                -930.51,
                9.67,
                5.057,
                "L1 - Main Entrance/Lobby - SL (Door)",
            ),
            spot(
                -30.49,
                -930.50,
                3.72,
                5.105,
                "B1 - Main Entrance/Lobby - SL (Door)",
            ),
            spot(
                -27.67,
                -939.13,
                3.72,
                4.923,
                "B1 - Main Entrance/Lobby - CL (Door)",
            ),
            spot(
                -26.94,
                -941.38,
                3.72,
                4.902,
                "B1 - Main Entrance/Lobby - CR (Door)",
            ),
            spot(
                -22.06,
                -956.96,
                3.72,
                4.824,
                "B1 - Main Entrance/Lobby - SR (Door)",
            ),
            spot(-12.90, -924.93, 14.67, 5.352, "P1 - Parking (Elevator)"),
            spot(-12.82, -924.82, 18.67, 5.134, "P2 - Parking (Elevator)"),
            spot(-12.79, -924.85, 22.67, 4.860, "P3 - Parking (Elevator)"),
            spot(-12.79, -924.87, 26.67, 5.325, "P4 - Parking (Elevator)"),
            spot(-16.85, -936.19, 35.28, 4.864, "L6 - Amenities (Door)"),
        ],
        exits: &[
            (
                spot(-16.21, -948.58, 189.16, 1.707, "PH2 - Main (Elevator)"),
                Exit::Door,
            ),
            (
                spot(-13.15, -953.75, 184.36, 3.074, "PH1 - Stairs (Door)"),
                Exit::Stairs,
            ),
            (
                spot(-13.13, -953.75, 189.36, 2.920, "PH2 - Stairs (Door)"),
                Exit::Stairs,
            ),
            (
                spot(-13.01, -953.71, 194.36, 2.919, "PH3 - Stairs (Door)"),
                Exit::Stairs,
            ),
            (
                spot(-16.22, -948.67, 184.36, 1.383, "PH1 - Main (Elevator)"),
                Exit::Door,
            ),
            (
                spot(-16.21, -948.62, 194.36, 1.407, "PH3 - Main (Elevator)"),
                Exit::Door,
            ),
            (
                spot(-5.07, -952.36, 164.36, 1.513, "SG1 - Sky Garage (Elevator)"),
                Exit::Lift,
            ),
            (
                spot(-5.06, -952.35, 168.36, 1.444, "SG2 - Sky Garage (Elevator)"),
                Exit::Lift,
            ),
            (
                spot(-5.06, -952.30, 184.36, 1.578, "PH1 - Sky Garage (Elevator)"),
                Exit::Door,
            ),
            (
                spot(-4.96, -952.31, 189.36, 1.863, "PH2 - Sky Garage (Elevator)"),
                Exit::Door,
            ),
        ],
        down: Some((
            spot(
                -32.55,
                -941.93,
                9.61,
                2.050,
                "L1 - Outside Main Entrance (Landing)",
            ),
            LOBBY,
        )),
        room: None,
        up: None,
        // By the lift on each level, facing out of it.
        floors: &[
            (
                spot(-14.25, -948.64, 184.36, 5.998, "Penthouse (Lower)"),
                "Penthouse, lower floor",
            ),
            (
                spot(-14.56, -948.86, 189.16, 5.981, "Penthouse (Middle)"),
                "Penthouse, middle floor",
            ),
            (
                spot(-14.44, -949.01, 194.36, 0.027, "Penthouse (Upper)"),
                "Penthouse, upper floor",
            ),
        ],
    },
];

/// A heading turned round, in `[0, 2π)`.
pub(crate) fn turned(heading: f32) -> f32 {
    let turned = (heading + PI).rem_euclid(TAU);
    if turned >= TAU { 0.0 } else { turned }
}

/// Whether `at` is on `spot`: within [`RADIUS`] on the flat and [`HEIGHT`] up or down.
pub(crate) fn at_spot(at: [f32; 3], spot: &Spot) -> bool {
    let (dx, dy, dz) = (at[0] - spot.at[0], at[1] - spot.at[1], at[2] - spot.at[2]);
    dx * dx + dy * dy <= RADIUS * RADIUS && dz.abs() < HEIGHT
}

/// How far `heading` is from the spot's, the shortest way round.
pub(crate) fn off(heading: f32, spot: &Spot) -> f32 {
    let difference = (heading - spot.heading).abs() % TAU;
    if difference > PI {
        TAU - difference
    } else {
        difference
    }
}

/// Whether `heading` faces the spot's saved way, within [`FACING`].
pub(crate) fn facing(heading: f32, spot: &Spot) -> bool {
    off(heading, spot) <= FACING
}

impl Place {
    /// The spot `index` of `side`.
    pub(crate) fn spot(&self, side: Side, index: usize) -> Option<&Spot> {
        match side {
            Side::Entrance => self.entrances.get(index),
            Side::Exit => self.exits.get(index).map(|(spot, _)| spot),
        }
    }

    /// Every spot, with where it is.
    fn spots(&self, place: usize) -> impl Iterator<Item = (Where, &Spot)> {
        let entrances = self.entrances.iter().enumerate().map(move |(index, spot)| {
            let at = Where {
                place,
                side: Side::Entrance,
                index,
            };
            (at, spot)
        });
        let exits = self
            .exits
            .iter()
            .enumerate()
            .map(move |(index, (spot, _))| {
                let at = Where {
                    place,
                    side: Side::Exit,
                    index,
                };
                (at, spot)
            });
        entrances.chain(exits)
    }
}

/// Every spot of every place.
fn every() -> impl Iterator<Item = (Where, &'static Spot)> {
    PLACES
        .iter()
        .enumerate()
        .flat_map(|(index, place)| place.spots(index))
}

/// The spot a player at `at` facing `heading` stands on, facing its way.
pub(crate) fn standing(at: [f32; 3], heading: f32) -> Option<Where> {
    every()
        .find(|(_, spot)| at_spot(at, spot) && facing(heading, spot))
        .map(|(at, _)| at)
}

/// The spot nearest to `at` within `within` metres, and how far it is.
pub(crate) fn nearest(at: [f32; 3], within: f32) -> Option<(Where, &'static Spot, f32)> {
    every()
        .map(|(place, spot)| {
            let d = [at[0] - spot.at[0], at[1] - spot.at[1], at[2] - spot.at[2]];
            (
                place,
                spot,
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(),
            )
        })
        .filter(|(_, _, distance)| *distance <= within)
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// The place and the spot `at` names.
pub(crate) fn spot_of(at: Where) -> Option<(&'static Place, &'static Spot)> {
    let place = PLACES.get(at.place)?;
    Some((place, place.spot(at.side, at.index)?))
}

/// The kind of a way out.
fn exit(place: &Place, index: usize) -> Option<Exit> {
    place.exits.get(index).map(|(_, exit)| *exit)
}

/// The kind of the spot `at`: `None` for an entrance.
pub(crate) fn kind(at: Where) -> Option<Exit> {
    match at.side {
        Side::Entrance => None,
        Side::Exit => exit(PLACES.get(at.place)?, at.index),
    }
}

fn saved(spot: &Spot, label: &'static str) -> Choice {
    Choice {
        label,
        to: spot.at,
        heading: spot.heading,
    }
}

/// Going down: to its landing, facing as saved, else to the main entrance turned round.
fn down(place: &Place) -> Option<Choice> {
    match place.down {
        Some((spot, label)) => Some(saved(&spot, label)),
        None => place.entrances.first().map(|spot| Choice {
            label: LOBBY,
            to: spot.at,
            heading: turned(spot.heading),
        }),
    }
}

/// Going to the room: to its landing, facing as saved, else outside its door turned round.
fn room(place: &Place) -> Option<Choice> {
    match place.room {
        Some(spot) => Some(saved(&spot, ROOM)),
        None => place.exits.first().map(|(spot, _)| Choice {
            label: ROOM,
            to: spot.at,
            heading: turned(spot.heading),
        }),
    }
}

/// The floors, top first.
fn floors(place: &Place) -> impl Iterator<Item = Choice> {
    place
        .floors
        .iter()
        .rev()
        .map(|(spot, label)| saved(spot, label))
}

/// The choices a spot offers, in the order shown; the first is the one picked at the start.
pub(crate) fn choices(at: Where) -> Vec<Choice> {
    let Some(place) = PLACES.get(at.place) else {
        return Vec::new();
    };
    let up = place.up.map(|(spot, label)| saved(&spot, label));
    match kind(at) {
        None if !place.floors.is_empty() => floors(place).collect(),
        None => room(place).into_iter().collect(),
        Some(Exit::Door | Exit::Stairs) => up.into_iter().chain(down(place)).collect(),
        Some(Exit::Away) => down(place).into_iter().chain(room(place)).collect(),
        Some(Exit::Lift) => floors(place).chain(down(place)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(place: usize, side: Side, index: usize) -> Vec<&'static str> {
        choices(Where { place, side, index })
            .iter()
            .map(|choice| choice.label)
            .collect()
    }

    fn place(name: &str) -> usize {
        PLACES.iter().position(|place| place.name == name).unwrap()
    }

    #[test]
    fn every_place_has_a_way_in_and_out_and_every_heading_is_radians() {
        let in_range = |heading: f32| (0.0..TAU).contains(&heading);
        for place in PLACES {
            assert!(
                !place.entrances.is_empty() && !place.exits.is_empty(),
                "{}",
                place.name
            );
            let mut spots: Vec<&Spot> = place.entrances.iter().collect();
            spots.extend(place.exits.iter().map(|(spot, _)| spot));
            spots.extend(place.down.iter().map(|(spot, _)| spot));
            spots.extend(place.room.iter());
            spots.extend(place.up.iter().map(|(spot, _)| spot));
            spots.extend(place.floors.iter().map(|(spot, _)| spot));
            for spot in spots {
                assert!(in_range(spot.heading), "{}: {}", place.name, spot.name);
                assert!(spot.at.iter().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn each_kind_of_spot_offers_its_choices_in_order() {
        let bayside = place("Bayside Apartments");
        let y = place("The Y Hotel");
        let pegassi = place("Pegassi Residences");
        // Bayside: the apartment's door goes to the lobby or the parking lot; a way in, the room.
        assert_eq!(labels(bayside, Side::Exit, 0), ["Lobby", "Parking lot"]);
        assert_eq!(labels(bayside, Side::Entrance, 2), ["Room"]);
        // The Y Hotel: the room's door offers the gym, then the lobby; a gym lift the lobby,
        // then the room.
        assert_eq!(labels(y, Side::Exit, 0), ["Gym", "Lobby"]);
        assert_eq!(labels(y, Side::Exit, 1), ["Lobby", "Room"]);
        assert_eq!(labels(y, Side::Exit, 2), ["Lobby", "Room"]);
        assert_eq!(labels(y, Side::Entrance, 0), ["Room"]);
        // The room lands on its landing, facing as saved.
        let room = choices(Where {
            place: y,
            side: Side::Entrance,
            index: 1,
        })[0];
        assert_eq!(room.heading, 5.853);
        // Pegassi: a street door asks for a floor, upper first; a sky garage lift the floors
        // and the lobby; a stair door or the penthouse lift, the lobby.
        let floors = [
            "Penthouse, upper floor",
            "Penthouse, middle floor",
            "Penthouse, lower floor",
        ];
        for index in 0..PLACES[pegassi].entrances.len() {
            assert_eq!(labels(pegassi, Side::Entrance, index), floors);
        }
        for index in [6, 7] {
            let mut expected = floors.to_vec();
            expected.push("Lobby");
            assert_eq!(labels(pegassi, Side::Exit, index), expected);
        }
        for index in [0, 1, 2, 3, 4, 5, 8, 9] {
            assert_eq!(labels(pegassi, Side::Exit, index), ["Lobby"]);
        }
        assert_eq!(
            kind(Where {
                place: pegassi,
                side: Side::Exit,
                index: 2
            }),
            Some(Exit::Stairs)
        );
    }

    #[test]
    fn going_to_a_spot_with_no_landing_turns_round() {
        let bayside = &PLACES[place("Bayside Apartments")];
        let room = room(bayside).unwrap();
        assert_eq!(room.to, bayside.exits[0].0.at);
        assert!((room.heading - (2.3 + PI)).abs() < 1e-5);
        // Wraps into [0, 2π).
        for heading in [0.0, 1.0, PI, 4.0, 6.2, TAU - 1e-6] {
            let turned = turned(heading);
            assert!((0.0..TAU).contains(&turned), "{heading}: {turned}");
            assert!((off(turned, &spot(0.0, 0.0, 0.0, heading, "")) - PI).abs() < 1e-3);
        }
        assert!((turned(4.0) - (4.0 - PI)).abs() < 1e-6);
        // A place with no landing goes down to its main entrance, turned round.
        static BARE: Place = Place {
            name: "bare",
            entrances: &[spot(1.0, 2.0, 3.0, 5.0, "in")],
            exits: &[(spot(4.0, 5.0, 6.0, 1.0, "out"), Exit::Door)],
            down: None,
            room: None,
            up: None,
            floors: &[],
        };
        let down = down(&BARE).unwrap();
        assert_eq!((down.label, down.to), ("Lobby", [1.0, 2.0, 3.0]));
        assert!((down.heading - (5.0 - PI)).abs() < 1e-6);
    }

    #[test]
    fn an_arrival_does_not_land_on_a_spot_that_asks_again() {
        // Where an arrival stands on a spot facing its way the trip's arrival rule keeps the
        // prompt down; the table has none.
        let mut asks = Vec::new();
        for (from, spot) in every() {
            for choice in choices(from) {
                if let Some(at) = standing(choice.to, choice.heading) {
                    let (place, landed) = spot_of(at).unwrap();
                    asks.push(format!(
                        "{}: {} -> {} lands on {}",
                        place.name, spot.name, choice.label, landed.name
                    ));
                }
            }
        }
        assert!(asks.is_empty(), "{asks:#?}");
    }

    #[test]
    fn every_trip_is_short_enough_for_the_server_to_accept() {
        // The server's motion check (romevi-server `validate.rs`) takes a jump of up to 450 m
        // once enough time has passed; the table's longest is far under.
        for (from, spot) in every() {
            for choice in choices(from) {
                let d: f32 = (0..3)
                    .map(|i| (choice.to[i] - spot.at[i]).powi(2))
                    .sum::<f32>()
                    .sqrt();
                assert!(d < 300.0, "{} -> {}: {d} m", spot.name, choice.label);
            }
        }
    }

    #[test]
    fn a_spot_is_two_metres_round_two_and_a_half_up_and_facing_within_1_22_rad() {
        let here = spot(10.0, 20.0, 30.0, 0.1, "here");
        assert!(at_spot([10.0, 20.0, 30.0], &here));
        assert!(at_spot([12.0, 20.0, 30.0], &here));
        assert!(!at_spot([12.01, 20.0, 30.0], &here));
        assert!(at_spot([11.4, 21.4, 30.0], &here));
        assert!(!at_spot([11.42, 21.42, 30.0], &here));
        assert!(at_spot([10.0, 20.0, 32.49], &here));
        assert!(!at_spot([10.0, 20.0, 32.5], &here));
        assert!(at_spot([10.0, 20.0, 27.51], &here));
        assert!(!at_spot([10.0, 20.0, 27.5], &here));
        // Facing: the shortest way round, across 0.
        assert!(facing(0.1 + 1.21, &here));
        assert!(!facing(0.1 + 1.23, &here));
        assert!(facing(TAU - 1.1, &here));
        assert!(!facing(TAU - 1.13, &here));
        assert!(facing(0.1 + TAU, &here));
        // On a real spot, facing its way: found; facing back: not.
        let bayside = &PLACES[place("Bayside Apartments")];
        let door = bayside.entrances[0];
        assert_eq!(
            standing(door.at, door.heading),
            Some(Where {
                place: place("Bayside Apartments"),
                side: Side::Entrance,
                index: 0
            })
        );
        assert_eq!(standing(door.at, turned(door.heading)), None);
        assert!(nearest([door.at[0] + 10.0, door.at[1], door.at[2]], 15.0).is_some());
        assert!(nearest([0.0, 0.0, 0.0], 15.0).is_none());
    }
}
