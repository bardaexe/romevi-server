// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::Order;
use romevi_session::shared_world::{Environment, SCHEMA};

use crate::config::{Setting, Takes, Value, When};
use romevi_session::shared_world::{GAME_FUEL_USE, MAX_FUEL_USE, MAX_POPULATION};

/// The population when the owner sets none: the game's own density.
const DEFAULT_POPULATION: f32 = 1.0;
/// What a population setting takes.
const POPULATION: Takes = Takes::Number(0.0, MAX_POPULATION as f64, "");

/// The setting of how much fuel vehicles use: how many times the game's own amount.
const VEHICLE_FUEL_USE: &str = "vehicle_fuel_use";

/// The settings of every game's world: its population, its vehicles' fuel and telemetry, and the weather at start
/// (which the reader keeps itself, as server.cfg reads it once).
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "population_crowd",
        POPULATION,
        Value::Number(DEFAULT_POPULATION as f64),
        module_path!(),
    ),
    Setting::live(
        "population_traffic",
        POPULATION,
        Value::Number(DEFAULT_POPULATION as f64),
        module_path!(),
    ),
    Setting::live(
        VEHICLE_FUEL_USE,
        Takes::Number(0.0, MAX_FUEL_USE as f64, ""),
        Value::Number(GAME_FUEL_USE as f64),
        module_path!(),
    ),
    Setting::live(
        "telemetry",
        Takes::Switch,
        Value::Switch(true),
        module_path!(),
    ),
    Setting {
        name: "world_weather",
        takes: Takes::Whole(0, u32::MAX as u64, ""),
        default: Value::Unset,
        owner: module_path!(),
        when: When::Start,
        variable: false,
    },
];
/// The seconds of a day.
const DAY: u64 = 86_400;
/// A world's identifier, in hex characters.
const ID_LEN: usize = 32;
/// How much faster than real time the world's clock runs.
const SPEED: u64 = 30;
/// A new world starts at noon.
pub(crate) const NOON: u32 = 43_200;

/// The world: its identity, its clock and its weather, as the world file keeps them.
pub(crate) struct Service {
    /// 32 lower-case hex characters, made once when the world file was new.
    id: String,
    /// Unix seconds when the clock was set.
    anchor: u64,
    /// Seconds into the day at the anchor.
    start: u32,
    weather: u32,
}

impl Service {
    /// The world as the world file keeps it (`crate::store::world`): its identifier (32 hex
    /// characters), the Unix second its clock was set (`anchor`), the seconds into the day then
    /// (`start`) and its weather. Refused when they are not a world's.
    pub fn new(id: String, anchor: u64, start: u32, weather: u32) -> anyhow::Result<Self> {
        if id.len() != ID_LEN
            || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || u64::from(start) >= DAY
        {
            anyhow::bail!("invalid stored world metadata");
        }
        Ok(Self {
            id,
            anchor,
            start,
            weather,
        })
    }

    /// The world's time of day at the wall-clock second `wall`: 30 times real time from the
    /// start at the anchor, wrapping at midnight.
    fn seconds_at(&self, wall: u64) -> u32 {
        let elapsed = wall.saturating_sub(self.anchor) % DAY;
        let seconds = (elapsed * SPEED + u64::from(self.start)) % DAY;
        u32::try_from(seconds).unwrap_or(0)
    }

    /// The world's clock and weather at the wall-clock second `wall`: bucket 0's
    /// (`crate::world::buckets`).
    pub fn sky(&self, wall: u64) -> crate::world::routing::Sky {
        crate::world::routing::Sky {
            seconds: self.seconds_at(wall),
            weather: self.weather,
            frozen: false,
            blend: None,
            speed: romevi_session::shared_world::DEFAULT_CLOCK_SPEED,
        }
    }

    /// Bucket 0's world order with the owner's `settings`, at the wall-clock second `wall`.
    #[cfg(test)]
    pub fn order(&self, settings: Settings, wall: u64) -> Order {
        let place = crate::world::routing::Place {
            bucket: 0,
            sky: self.sky(wall),
            population: true,
        };
        self.order_in(settings, &place, wall)
    }

    /// The world order for a game in `place` (its bucket's clock, weather and population), with
    /// the owner's `settings`, sent at the wall-clock second `wall` (its revision).
    pub fn order_in(
        &self,
        settings: Settings,
        place: &crate::world::routing::Place,
        wall: u64,
    ) -> Order {
        let (crowd, traffic) = if place.population {
            (settings.crowd, settings.traffic)
        } else {
            (0.0, 0.0)
        };
        Order::World(Environment {
            schema: SCHEMA,
            id: self.id.clone(),
            seconds: place.sky.seconds,
            weather: place.sky.weather,
            revision: wall,
            crowd,
            traffic,
            telemetry: settings.telemetry,
            bucket: place.bucket,
            frozen: place.sky.frozen,
            blend: place.sky.blend,
            speed: place.sky.speed,
            fuel_use: settings.fuel_use,
        })
    }
}

/// What the server's owner sets for every game, from the convars: `population_crowd` and
/// `population_traffic` (0 to 1.5, 1 the game's own density; they replace the player's own
/// density setting on this server), `vehicle_fuel_use` (0 to 10, 1 the game's own use, 0 none)
/// and `telemetry` (on unless `0`, `false` or `off`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    pub crowd: f32,
    pub traffic: f32,
    pub fuel_use: f32,
    pub telemetry: bool,
}

impl Settings {
    pub(crate) fn from_convars(convars: &std::collections::BTreeMap<String, String>) -> Self {
        let number = |name: &str, default: f32, most: f32| {
            convars
                .get(name)
                .and_then(|value| value.trim().parse::<f32>().ok())
                .filter(|value| value.is_finite())
                .map_or(default, |value| value.clamp(0.0, most))
        };
        let population = |name: &str| number(name, DEFAULT_POPULATION, MAX_POPULATION);
        Self {
            crowd: population("population_crowd"),
            traffic: population("population_traffic"),
            fuel_use: number(VEHICLE_FUEL_USE, GAME_FUEL_USE, MAX_FUEL_USE),
            telemetry: convars
                .get("telemetry")
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(true),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_owner_s_settings_come_from_convars_within_bounds() {
        let convars = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(
            Settings::from_convars(&convars(&[])),
            Settings {
                crowd: 1.0,
                traffic: 1.0,
                fuel_use: 1.0,
                telemetry: true
            }
        );
        let set = Settings::from_convars(&convars(&[
            ("population_crowd", "0.25"),
            ("population_traffic", "9"),
            ("vehicle_fuel_use", "0"),
            ("telemetry", "off"),
        ]));
        assert_eq!((set.crowd, set.traffic, set.telemetry), (0.25, 1.5, false));
        assert_eq!(set.fuel_use, 0.0);
        let odd = Settings::from_convars(&convars(&[
            ("population_crowd", "lots"),
            ("population_traffic", "-1"),
            ("vehicle_fuel_use", "99"),
            ("telemetry", "1"),
        ]));
        assert_eq!((odd.crowd, odd.traffic, odd.telemetry), (1.0, 0.0, true));
        assert_eq!(odd.fuel_use, MAX_FUEL_USE);
        let service = Service::new("0".repeat(32), 0, NOON, 0).unwrap();
        let romevi_session::Order::World(state) = service.order(set, 0) else {
            panic!("the world's order");
        };
        assert_eq!(state.population(), (0.25, 1.5));
        assert_eq!(state.fuel_use, 0.0);
        assert!(!state.telemetry);
    }

    #[test]
    fn the_clock_runs_thirty_times_real_time_from_its_anchor_and_wraps() {
        let service = Service {
            id: "0".repeat(32),
            anchor: 100,
            start: 86_390,
            weather: 0,
        };
        assert_eq!(service.seconds_at(101), 20);
        assert_eq!(service.seconds_at(99), 86_390);
        assert!(service.seconds_at(u64::MAX) < 86_400);
    }

    #[test]
    fn a_stored_world_is_checked() {
        assert!(Service::new("ab".repeat(16), 0, NOON, 0).is_ok());
        assert!(Service::new("xy".repeat(16), 0, NOON, 0).is_err());
        assert!(Service::new("ab".repeat(15), 0, NOON, 0).is_err());
        assert!(Service::new("ab".repeat(16), 0, DAY as u32, 0).is_err());
    }
}
