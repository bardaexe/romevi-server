// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's world settings as a game holds them: the clock, the weather, how full the
//! streets are and whether the game sends telemetry. They arrive as the event `romevi:world`
//! (schema 2) when the push stream opens, every minute, and when the server's settings change.
//! On a server with routing buckets (worlds side by side), the clock, weather and population are
//! the player's bucket's: the event comes again at once when the player changes bucket or a
//! resource changes theirs, and names the bucket (`bucket`, absent for bucket 0) and whether its
//! clock stands still (`frozen`, absent when it runs).
use crate::Error;
use serde::{Deserialize, Serialize};

/// The name of the event that carries the world.
pub const WORLD: &str = "romevi:world";
/// The schema of the world a game reads.
pub const SCHEMA: u32 = 2;
/// Seconds in a day.
const DAY: u32 = 86_400;

/// The most a population setting may scale the game's own density.
pub const MAX_POPULATION: f32 = 1.5;
/// The length of a shared world's id: 16 bytes as hex.
const WORLD_ID_TEXT_LEN: usize = 32;

/// The server's world as the event `romevi:world` (schema 2) carries it. Its JSON form is the
/// wire format; a key it does not know is refused.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    /// 2.
    pub schema: u32,
    /// The world's id: 32 hex digits.
    pub id: String,
    /// The time of day, in seconds after midnight.
    pub seconds: u32,
    /// The game's weather key; 0 keeps the game's own.
    pub weather: u32,
    /// Grows with each change of this world.
    pub revision: u64,
    /// Pedestrians, from 0 to [`MAX_POPULATION`]; 1 is the game's own density.
    pub crowd: f32,
    /// Vehicles, as `crowd`.
    pub traffic: f32,
    /// Whether the game sends telemetry.
    pub telemetry: bool,
    /// The player's routing bucket; left out for bucket 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bucket: u32,
    /// Whether the bucket's clock stands still; left out when it runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frozen: bool,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}
impl Environment {
    /// Read one argument of `romevi:world`. Populations out of range are kept as they came
    /// ([`Environment::population`] clamps them); everything else out of range is refused.
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        Self::deserialize(value)
            .map_err(|_| Error::BadFrame)?
            .checked()
    }

    /// The world, when it is one a game takes: as [`Environment::parse`] checks it.
    pub fn checked(self) -> Result<Self, Error> {
        let world = self;
        let id_ok =
            world.id.len() == WORLD_ID_TEXT_LEN && world.id.bytes().all(|b| b.is_ascii_hexdigit());
        if world.schema != SCHEMA
            || !id_ok
            || world.seconds >= DAY
            || !world.crowd.is_finite()
            || !world.traffic.is_finite()
        {
            return Err(Error::BadFrame);
        }
        Ok(world)
    }

    /// The population settings, clamped to 0 to [`MAX_POPULATION`]: pedestrians, vehicles.
    pub fn population(&self) -> (f32, f32) {
        (
            self.crowd.clamp(0.0, MAX_POPULATION),
            self.traffic.clamp(0.0, MAX_POPULATION),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_old_or_malformed_world_data_and_clamps_population() {
        let good = serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":10,"weather":0,"revision":1,"crowd":3.0,"traffic":-1.0,"telemetry":true});
        assert_eq!(Environment::parse(&good).unwrap().population(), (1.5, 0.0));
        assert!(Environment::parse(&serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":86400,"weather":0,"revision":1,"crowd":1.0,"traffic":1.0,"telemetry":true})).is_err());
        // A routing bucket's: its number, and a clock that stands still.
        let bucket = serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":10,"weather":7,"revision":1,"crowd":0.0,"traffic":0.0,"telemetry":true,"bucket":3,"frozen":true});
        let parsed = Environment::parse(&bucket).unwrap();
        assert_eq!((parsed.bucket, parsed.frozen, parsed.weather), (3, true, 7));
        assert_eq!(Environment::parse(&good).unwrap().bucket, 0);
        assert!(!Environment::parse(&good).unwrap().frozen);
        // Schema 1 (protocol 13) had no population or telemetry.
        assert!(Environment::parse(&serde_json::json!({"schema":1,"id":"a".repeat(32),"seconds":0,"weather":0,"revision":1})).is_err());
    }
}
