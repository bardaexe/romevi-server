// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's sit (protocol 26): the seat the game has them in, a bench or a chair, or another
//! of the game's scenario points (a rail they lean on), so the other games sit their stand-in
//! there too instead of floating it over the seat with the body pose alone.
//!
//! The player's game says when its player settles in a scenario and when they leave it
//! (`ToServer::Sit`, `player.sit`): where the seat is ([`Sit::at`]), the way they face on it
//! and, when the game told it, the scenario's type ([`Sit::scenario`]). The server takes it only
//! from a player on foot and alive, within [`HELD_WITHIN`] of where their own state puts them,
//! and only so often; it keeps it while the player stays there, and tells every game
//! ([`crate::Order::Sits`]): each player's sit when it starts or ends, all of them when a push
//! stream opens. Each game starts the sit on that player's stand-in with the game's own scenario
//! task at that point, and ends it when the sit ends or the stand-in's player is no longer there.
//!
//! The protocol checks the shape ([`Sit::check`]) and the place against a state
//! ([`Sit::holds_at`]); which seat is there is the game's own map to say.

use serde::{Deserialize, Serialize};

/// The furthest the player's place may be from their seat (metres) while their game says they
/// sit there: beyond it the game stops saying so.
pub const REPORT_WITHIN: f32 = 1.5;
/// The furthest a seat may be from where the player's state puts them (metres) for the server and
/// the other games to take it: a little more than [`REPORT_WITHIN`], for the time between a
/// state and the report.
pub const HELD_WITHIN: f32 = 2.0;
/// A full turn, in degrees: a heading is `0..FULL_TURN`.
pub const FULL_TURN: f32 = 360.0;

/// A seat a player sits at, as their game reports it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sit {
    /// The type of the game's scenario they play there (its 32-bit hash), or 0 when their game
    /// could not tell: the seat's point alone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub scenario: u32,
    /// Where the seat is, in world coordinates: the scenario point's own place, or where the
    /// player settled when the game named no point.
    pub at: [f32; 3],
    /// The way they face there, in degrees, `0..360`.
    pub heading: f32,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Why a sit is not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SitProblem {
    #[error("a seat's place and heading are numbers")]
    NotNumbers,
    #[error("a seat's heading is from 0 to 360 degrees")]
    Heading,
    #[error("a seat is somewhere: its scenario or a place that is not the world's origin")]
    Nowhere,
}

impl Sit {
    /// Whether this is a sit: numbers that are numbers, a heading of `0..360`, a scenario or a
    /// place (not neither).
    pub fn check(&self) -> Result<(), SitProblem> {
        if !self.at.iter().chain([&self.heading]).all(|v| v.is_finite()) {
            return Err(SitProblem::NotNumbers);
        }
        if !(0.0..FULL_TURN).contains(&self.heading) {
            return Err(SitProblem::Heading);
        }
        if self.scenario == 0 && self.at == [0.0; 3] {
            return Err(SitProblem::Nowhere);
        }
        Ok(())
    }

    /// How far the seat is from `position` (metres).
    pub fn distance_to(&self, position: [f32; 3]) -> f32 {
        (0..3)
            .map(|axis| (self.at[axis] - position[axis]).powi(2))
            .sum::<f32>()
            .sqrt()
    }

    /// Whether a player at `position` may sit here: within [`HELD_WITHIN`].
    pub fn holds_at(&self, position: [f32; 3]) -> bool {
        self.distance_to(position) <= HELD_WITHIN
    }
}

/// A heading in degrees brought into `0..360`.
pub fn wrap_heading(degrees: f32) -> f32 {
    let wrapped = degrees.rem_euclid(FULL_TURN);
    // `rem_euclid` of a value just under 0 can round up to a full turn.
    if wrapped >= FULL_TURN { 0.0 } else { wrapped }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench() -> Sit {
        Sit {
            scenario: 0xA1B2_C3D4,
            at: [10.0, 20.0, 30.0],
            heading: 90.0,
        }
    }

    #[test]
    fn a_sit_is_numbers_a_heading_in_range_and_somewhere() {
        assert_eq!(bench().check(), Ok(()));
        let point_alone = Sit {
            scenario: 0,
            ..bench()
        };
        assert_eq!(point_alone.check(), Ok(()));
        let nowhere = Sit {
            scenario: 0,
            at: [0.0; 3],
            heading: 0.0,
        };
        assert_eq!(nowhere.check(), Err(SitProblem::Nowhere));
        let lost = Sit {
            at: [f32::NAN, 0.0, 0.0],
            ..bench()
        };
        assert_eq!(lost.check(), Err(SitProblem::NotNumbers));
        for heading in [-0.5, FULL_TURN, f32::INFINITY] {
            let turned = Sit { heading, ..bench() };
            assert!(turned.check().is_err(), "{heading}");
        }
    }

    #[test]
    fn a_seat_holds_for_a_player_within_two_metres() {
        let seat = bench();
        assert!(seat.holds_at([10.0, 20.0 + HELD_WITHIN, 30.0]));
        assert!(!seat.holds_at([10.0, 20.0 + HELD_WITHIN + 0.01, 30.0]));
        assert!((seat.distance_to([13.0, 24.0, 30.0]) - 5.0).abs() < 1e-5);
    }

    #[test]
    fn headings_wrap_into_a_turn() {
        assert_eq!(wrap_heading(450.0), 90.0);
        assert_eq!(wrap_heading(-90.0), 270.0);
        assert_eq!(wrap_heading(-1e-7), 0.0);
        assert!(bench().check().is_ok());
    }

    #[test]
    fn the_wire_leaves_an_unknown_scenario_out() {
        let point_alone = Sit {
            scenario: 0,
            ..bench()
        };
        let text = serde_json::to_string(&point_alone).unwrap();
        assert_eq!(text, r#"{"at":[10.0,20.0,30.0],"heading":90.0}"#);
        assert_eq!(serde_json::from_str::<Sit>(&text).unwrap(), point_alone);
    }
}
