// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's world settings as a game holds them: the clock, the weather, how full the
//! streets are and whether the game sends telemetry. They arrive as the order `world`
//! ([`crate::Order::World`], schema 2) when the push stream opens, every minute, and when the
//! server's settings change. On a server with routing buckets (worlds side by side), the clock,
//! weather and population are the player's bucket's: the order comes again at once when the
//! player changes bucket or a
//! resource changes theirs, and names the bucket (`bucket`, absent for bucket 0) and whether its
//! clock stands still (`frozen`, absent when it runs). Protocol 20: while the weather changes from
//! one to another over a while, the order says from which and how far along ([`Blend`], `blend`,
//! absent when the weather holds). Protocol 26: the clock's speed (`speed`, how many times faster
//! than real time; absent when it is [`DEFAULT_CLOCK_SPEED`]). Protocol 51: how much fuel vehicles
//! use (`fuel_use`; absent when it is the game's own, [`GAME_FUEL_USE`]).
use crate::Error;
use serde::{Deserialize, Serialize};

/// The schema of the world a game reads.
pub const SCHEMA: u32 = 2;
/// Seconds in a day.
const DAY: u32 = 86_400;

/// The most a population setting may scale the game's own density.
pub const MAX_POPULATION: f32 = 1.5;
/// The length of a shared world's id: 16 bytes as hex.
const WORLD_ID_TEXT_LEN: usize = 32;
/// The longest a change of weather may take: ten minutes, in milliseconds.
pub const MAX_BLEND_MS: u32 = 600_000;
/// How many times faster than real time a world's clock runs unless a resource sets another
/// speed: the server's own clock always runs at it.
pub const DEFAULT_CLOCK_SPEED: f32 = 30.0;
/// The fastest a world's clock may run: a game day in a real minute.
pub const MAX_CLOCK_SPEED: f32 = 1440.0;
/// How much fuel vehicles use when the server's owner sets nothing: the game's own amount.
pub const GAME_FUEL_USE: f32 = 1.0;
/// The most a server may scale the game's own use of fuel.
pub const MAX_FUEL_USE: f32 = 10.0;

/// The server's world as the order `world` (schema 2) carries it. Its JSON form is the wire
/// format; a key it does not know is refused.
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
    /// The weather changes to `weather` from another; left out when it holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<Blend>,
    /// How many times faster than real time the clock runs: above 0, at most
    /// [`MAX_CLOCK_SPEED`]; left out when it is [`DEFAULT_CLOCK_SPEED`].
    #[serde(default = "default_speed", skip_serializing_if = "is_default_speed")]
    pub speed: f32,
    /// How much fuel vehicles use, from 0 (none) to [`MAX_FUEL_USE`]; left out when it is the
    /// game's own, [`GAME_FUEL_USE`].
    #[serde(default = "game_fuel_use", skip_serializing_if = "is_game_fuel_use")]
    pub fuel_use: f32,
}

/// A change of weather under way: from `from` to the order's `weather` over `duration_ms`, of
/// which `elapsed_ms` had passed when the server sent the order. A game goes on from there by its
/// own clock, as it does with the time of day.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blend {
    /// The weather it changes from (the game's key, never 0).
    pub from: u32,
    /// How far along it was when sent, in milliseconds.
    pub elapsed_ms: u32,
    /// How long the whole change takes, in milliseconds: 1 to [`MAX_BLEND_MS`].
    pub duration_ms: u32,
}

impl Blend {
    /// How far the change is `since_sent` milliseconds after the order was sent: 0 all `from`,
    /// 1 all the new weather.
    pub fn fraction(&self, since_sent: u64) -> f32 {
        if self.duration_ms == 0 {
            return 1.0;
        }
        let done = u64::from(self.elapsed_ms).saturating_add(since_sent);
        (done as f64 / f64::from(self.duration_ms)).min(1.0) as f32
    }

    /// Whether this is a change a game takes: from a weather, within the longest time, not yet
    /// over when sent.
    fn valid(&self) -> bool {
        self.from != 0
            && (1..=MAX_BLEND_MS).contains(&self.duration_ms)
            && self.elapsed_ms < self.duration_ms
    }
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

fn default_speed() -> f32 {
    DEFAULT_CLOCK_SPEED
}

fn is_default_speed(speed: &f32) -> bool {
    *speed == DEFAULT_CLOCK_SPEED
}

fn game_fuel_use() -> f32 {
    GAME_FUEL_USE
}

fn is_game_fuel_use(fuel_use: &f32) -> bool {
    *fuel_use == GAME_FUEL_USE
}

/// Whether `speed` is one a world's clock may run at: above 0, at most [`MAX_CLOCK_SPEED`].
pub fn valid_speed(speed: f32) -> bool {
    speed.is_finite() && speed > 0.0 && speed <= MAX_CLOCK_SPEED
}
impl Environment {
    /// Read one argument of the order `world`. Populations out of range are kept as they came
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
            || !valid_speed(world.speed)
            || !(0.0..=MAX_FUEL_USE).contains(&world.fuel_use)
            || world
                .blend
                .is_some_and(|blend| !blend.valid() || world.weather == 0)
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

    #[test]
    fn a_change_of_weather_goes_on_from_where_it_was_sent() {
        let changing = |blend: serde_json::Value| {
            Environment::parse(
                &serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":10,"weather":7,"revision":1,"crowd":1.0,"traffic":1.0,"telemetry":true,"blend":blend}),
            )
        };
        let world =
            changing(serde_json::json!({"from":3,"elapsed_ms":10_000,"duration_ms":40_000}))
                .unwrap();
        let blend = world.blend.unwrap();
        assert_eq!(blend.fraction(0), 0.25);
        assert_eq!(blend.fraction(10_000), 0.5);
        assert_eq!(blend.fraction(30_000), 1.0);
        assert_eq!(blend.fraction(u64::MAX), 1.0, "and stays there");
        // A change from nothing, over nothing, too long, or over already is refused.
        for bad in [
            serde_json::json!({"from":0,"elapsed_ms":0,"duration_ms":1000}),
            serde_json::json!({"from":3,"elapsed_ms":0,"duration_ms":0}),
            serde_json::json!({"from":3,"elapsed_ms":0,"duration_ms":MAX_BLEND_MS + 1}),
            serde_json::json!({"from":3,"elapsed_ms":1000,"duration_ms":1000}),
            serde_json::json!({"from":3,"elapsed_ms":0,"duration_ms":1000,"extra":1}),
        ] {
            assert!(changing(bad.clone()).is_err(), "{bad}");
        }
        // Nor is a change to the game's own weather.
        assert!(Environment::parse(&serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":10,"weather":0,"revision":1,"crowd":1.0,"traffic":1.0,"telemetry":true,"blend":{"from":3,"elapsed_ms":0,"duration_ms":1000}})).is_err());
        // Left out when the weather holds.
        let holding = Environment {
            blend: None,
            ..world
        };
        assert!(
            serde_json::to_value(&holding)
                .unwrap()
                .get("blend")
                .is_none()
        );
    }

    #[test]
    fn fuel_is_used_as_the_game_does_unless_it_says_another() {
        let with = |fuel_use: Option<f64>| {
            let mut world = serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":10,"weather":7,"revision":1,"crowd":1.0,"traffic":1.0,"telemetry":true});
            if let Some(fuel_use) = fuel_use {
                world["fuel_use"] = fuel_use.into();
            }
            Environment::parse(&world)
        };
        let usual = with(None).unwrap();
        assert_eq!(usual.fuel_use, GAME_FUEL_USE);
        let sent = serde_json::to_value(&usual).unwrap();
        assert!(sent.get("fuel_use").is_none(), "left out again");
        for used in [0.0, 0.5, f64::from(MAX_FUEL_USE)] {
            let world = with(Some(used)).unwrap();
            assert_eq!(f64::from(world.fuel_use), used);
            let sent = serde_json::to_value(&world).unwrap();
            assert_eq!(Environment::parse(&sent).unwrap(), world, "there and back");
        }
        for bad in [-0.5, f64::from(MAX_FUEL_USE) + 1.0] {
            assert!(with(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_clock_s_speed_is_30_unless_it_says_another() {
        let with = |speed: Option<serde_json::Value>| {
            let mut world = serde_json::json!({"schema":2,"id":"a".repeat(32),"seconds":10,"weather":7,"revision":1,"crowd":1.0,"traffic":1.0,"telemetry":true});
            if let Some(speed) = speed {
                world["speed"] = speed;
            }
            Environment::parse(&world)
        };
        // Absent: 30, and left out again when it is 30.
        let usual = with(None).unwrap();
        assert_eq!(usual.speed, DEFAULT_CLOCK_SPEED);
        assert!(serde_json::to_value(&usual).unwrap().get("speed").is_none());
        // Real time and a day a minute go there and back.
        for speed in [1.0, MAX_CLOCK_SPEED, 0.5] {
            let world = with(Some(serde_json::json!(speed))).unwrap();
            assert_eq!(world.speed, speed);
            let sent = serde_json::to_value(&world).unwrap();
            assert_eq!(sent["speed"], serde_json::json!(speed));
            assert_eq!(Environment::parse(&sent).unwrap(), world);
        }
        // A clock that stands still is `frozen`, not speed 0; nothing runs backwards or faster
        // than a day a minute.
        for bad in [0.0, -1.0, f64::from(MAX_CLOCK_SPEED) + 1.0] {
            assert!(with(Some(serde_json::json!(bad))).is_err(), "{bad}");
        }
        assert!(with(Some(serde_json::json!("fast"))).is_err());
    }
}
