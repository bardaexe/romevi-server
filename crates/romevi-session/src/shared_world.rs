// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's world settings as a game holds them: the clock, the weather, how full the
//! streets are and whether the game sends telemetry. They arrive as the event `romevi:world`
//! (schema 2) when the push stream opens, every minute, and when the server's settings change.
//! On a server with routing buckets (worlds side by side), the clock, weather and population are
//! the player's bucket's: the event comes again at once when the player changes bucket or a
//! resource changes theirs, and names the bucket (`bucket`, absent for bucket 0) and whether its
//! clock stands still (`frozen`, absent when it runs).
use crate::{Error, resource::Event};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// The most a population setting may scale the game's own density.
pub const MAX_POPULATION: f32 = 1.5;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)] #[serde(deny_unknown_fields)] pub struct Environment { pub schema: u32, pub id: String, pub seconds: u32, pub weather: u32, pub revision: u64, pub crowd: f32, pub traffic: f32, pub telemetry: bool, #[serde(default, skip_serializing_if = "is_zero")] pub bucket: u32, #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub frozen: bool, } // B-a §8.1 Environment

fn is_zero(value: &u32) -> bool {
    *value == 0
}
impl Environment { // B-a stub
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> { let _ = value; todo!("B-a §8.2 parse") }

    /// The population settings, clamped to 0 to [`MAX_POPULATION`]: pedestrians, vehicles.
    pub fn population(&self) -> (f32, f32) {
        (
            self.crowd.clamp(0.0, MAX_POPULATION),
            self.traffic.clamp(0.0, MAX_POPULATION),
        )
    }
} // B-a stub
pub fn clear() { todo!("B-a §8.3 clear") }
pub fn current() -> Option<Environment> { todo!("B-a §8.3 current") }
pub fn receive(events: &[Event]) -> Result<(), Error> { let _ = events; todo!("B-a §8.3 receive") }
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
