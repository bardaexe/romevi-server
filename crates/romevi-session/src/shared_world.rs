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
use std::sync::{Mutex, PoisonError};

/// The name of the event that carries the world.
const WORLD: &str = "romevi:world";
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
        let world = Self::deserialize(value).map_err(|_| Error::BadFrame)?;
        let id_ok =
            world.id.len() == WORLD_ID_TEXT_LEN && world.id.bytes().all(|b| b.is_ascii_hexdigit());
        if world.schema != 2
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

/// The world the game holds, shared by the session thread (which receives) and the game's frame
/// (which reads). An update only replaces the value and never calls into the game, so the lock
/// is held for moments.
static HELD: Mutex<Option<Environment>> = Mutex::new(None);

/// The session ended: forget the world.
pub fn clear() {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The world the server last sent, if any. An update in progress is waited for, never read as
/// none.
pub fn current() -> Option<Environment> {
    HELD.lock().ok()?.clone()
}

/// Take the `romevi:world` events among `events`, in order. A newer revision of the same world,
/// or another world, replaces the one held; an older revision is ignored. The first malformed
/// one fails the call, and those before it stay applied.
pub fn receive(events: &[Event]) -> Result<(), Error> {
    for event in events.iter().filter(|event| event.name == WORLD) {
        let world = Environment::parse(event.args.first().ok_or(Error::BadFrame)?)?;
        let mut held = HELD.lock().map_err(|_| Error::BadFrame)?;
        let replaces = held
            .as_ref()
            .is_none_or(|old| old.id != world.id || world.revision >= old.revision);
        if replaces {
            *held = Some(world);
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

/// Tests of the world the process holds: they share it, so they take turns.
#[cfg(test)]
mod contention_tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    static TURN: Mutex<()> = Mutex::new(());

    fn world(id: char, revision: u64) -> Environment {
        Environment {
            schema: 2,
            id: id.to_string().repeat(32),
            seconds: 3600,
            weather: 0,
            revision,
            crowd: 1.0,
            traffic: 1.0,
            telemetry: false,
            bucket: 0,
            frozen: false,
        }
    }

    fn event(world: &Environment) -> Event {
        Event::new(WORLD, vec![serde_json::to_value(world).unwrap()]).unwrap()
    }

    #[test]
    fn a_network_update_does_not_make_the_current_world_disappear() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let held = world('a', 1);
        let mut guard = HELD.lock().unwrap();
        *guard = Some(held.clone());
        let (sender, answers) = mpsc::channel();
        let reader = std::thread::spawn(move || sender.send(current()).unwrap());
        // While an update holds the lock, the reader waits rather than reading none.
        assert!(matches!(
            answers.recv_timeout(Duration::from_millis(200)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(guard);
        let read = answers.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(read, Some(held));
        reader.join().unwrap();
        clear();
        assert!(current().is_none());
    }

    #[test]
    fn the_newest_revision_of_a_world_is_kept() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        clear();
        receive(&[event(&world('a', 5))]).unwrap();
        receive(&[event(&world('a', 4))]).unwrap();
        assert_eq!(current().unwrap().revision, 5);
        receive(&[event(&world('a', 5)), event(&world('a', 6))]).unwrap();
        assert_eq!(current().unwrap().revision, 6);
        // Another world replaces it, whatever its revision.
        receive(&[event(&world('b', 1))]).unwrap();
        assert_eq!(current().unwrap(), world('b', 1));
        // Other events are not looked at.
        let other = Event::new("romevi:features", vec![serde_json::json!(1)]).unwrap();
        receive(&[other]).unwrap();
        assert_eq!(current().unwrap(), world('b', 1));
        // A world event without its argument fails, after the ones before it were applied.
        let empty = Event::new(WORLD, vec![]).unwrap();
        assert!(matches!(
            receive(&[event(&world('c', 1)), empty]),
            Err(Error::BadFrame)
        ));
        assert_eq!(current().unwrap(), world('c', 1));
        clear();
        assert!(current().is_none());
    }
}
