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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub schema: u32,
    pub id: String,
    /// The time of day, in seconds after midnight.
    pub seconds: u32,
    /// The game's weather key; 0 leaves the game's own weather.
    pub weather: u32,
    pub revision: u64,
    /// Pedestrians, 0 (none) to [`MAX_POPULATION`]; 1 is the game's own density.
    pub crowd: f32,
    /// Moving and parked vehicles, as `crowd`.
    pub traffic: f32,
    /// Whether the game sends telemetry to the portal (the server owner may only turn it off).
    pub telemetry: bool,
    /// The player's routing bucket; 0, the default world, when absent.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bucket: u32,
    /// The clock stands still at `seconds` (a resource froze the bucket's time).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frozen: bool,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}
impl Environment {
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        let state: Self = serde_json::from_value(value.clone()).map_err(|_| Error::BadFrame)?;
        if state.schema != 2
            || state.id.len() != 32
            || !state.id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || state.seconds >= 86400
            || !state.crowd.is_finite()
            || !state.traffic.is_finite()
        {
            return Err(Error::BadFrame);
        }
        Ok(state)
    }

    /// The population settings, clamped to 0 to [`MAX_POPULATION`]: pedestrians, vehicles.
    pub fn population(&self) -> (f32, f32) {
        (
            self.crowd.clamp(0.0, MAX_POPULATION),
            self.traffic.clamp(0.0, MAX_POPULATION),
        )
    }
}
static ENVIRONMENT: Mutex<Option<Environment>> = Mutex::new(None);
pub fn clear() {
    *ENVIRONMENT
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
}
// Metadata updates only replace owned values; they never call the native
// owner. A busy update must not look like leaving the current server world.
pub fn current() -> Option<Environment> {
    ENVIRONMENT.lock().ok()?.clone()
}
pub fn receive(events: &[Event]) -> Result<(), Error> {
    for event in events.iter().filter(|event| event.name == "romevi:world") {
        let state = Environment::parse(event.args.first().ok_or(Error::BadFrame)?)?;
        let mut current = ENVIRONMENT.lock().map_err(|_| Error::BadFrame)?;
        if current
            .as_ref()
            .is_none_or(|previous| previous.id != state.id || previous.revision <= state.revision)
        {
            *current = Some(state);
        }
    }
    Ok(())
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
#[cfg(test)]
mod contention_tests {
    use super::*;
    #[test]
    fn a_network_update_does_not_make_the_current_world_disappear() {
        // Given a valid world while its network update holds the metadata lock.
        let expected = Environment {
            schema: 2,
            id: "a".repeat(32),
            seconds: 0,
            weather: 0,
            revision: 1,
            crowd: 1.0,
            traffic: 1.0,
            telemetry: true,
            bucket: 0,
            frozen: false,
        };
        let mut update = ENVIRONMENT.lock().unwrap();
        *update = Some(expected.clone());
        let (send, receive) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || send.send(current()).unwrap());
        // When the native owner samples that world during the update.
        let early = receive.recv_timeout(std::time::Duration::from_millis(50));
        drop(update);
        let observed = early.unwrap_or_else(|_| {
            receive
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
        });
        reader.join().unwrap();
        *ENVIRONMENT.lock().unwrap() = None;
        // Then contention cannot masquerade as leaving the server world.
        assert_eq!(observed, Some(expected));
    }
}
