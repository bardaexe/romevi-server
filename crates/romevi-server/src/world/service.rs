// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::{Error, resource::Event};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

use crate::config::{Setting, Takes, Value, When};
use romevi_session::shared_world::MAX_POPULATION;

/// The population when the owner sets none: the game's own density.
const DEFAULT_POPULATION: f32 = 1.0;
/// What a population setting takes.
const POPULATION: Takes = Takes::Number(0.0, MAX_POPULATION as f64, "");

/// The settings of every game's world: its population and telemetry, and the weather at start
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
/// How much faster than real time the world's clock runs.
const SPEED: u64 = 30;
/// A new world starts at noon.
const NOON: u32 = 43_200;

/// The world as `db/world.sqlite` keeps it: its identity, its clock and its weather.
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
    /// Opens the world file at `path` (`:memory:` works) and reads its metadata, making a new
    /// world when it has none, its clock set at the wall-clock second `wall`. A `weather` given
    /// (server.cfg's `set world_weather`) replaces the stored one.
    pub fn open(path: &Path, weather: Option<u32>, wall: u64) -> anyhow::Result<Self> {
        let mut db = Connection::open(path)?;
        // Answers with the mode it took (`memory` for an in-memory database).
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        db.execute(
            "CREATE TABLE IF NOT EXISTS world_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            [],
        )?;
        let tx = db.transaction()?;
        let read =
            |tx: &rusqlite::Transaction<'_>, key: &str| -> rusqlite::Result<Option<String>> {
                tx.query_row(
                    "SELECT value FROM world_metadata WHERE key = ?1",
                    params![key],
                    |row| row.get(0),
                )
                .optional()
            };
        let write = |tx: &rusqlite::Transaction<'_>, key: &str, value: String| {
            tx.execute(
                "INSERT INTO world_metadata (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
        };
        if read(&tx, "id")?.is_none() {
            let mut random = [0u8; 16];
            getrandom::fill(&mut random)
                .map_err(|error| anyhow::anyhow!("world identifier: {error}"))?;
            let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            write(&tx, "id", id)?;
            write(&tx, "anchor", wall.to_string())?;
            write(&tx, "start", NOON.to_string())?;
            write(&tx, "weather", "0".to_owned())?;
        }
        if let Some(weather) = weather {
            write(&tx, "weather", weather.to_string())?;
        }
        let value = |key: &str| -> anyhow::Result<String> {
            read(&tx, key)?.ok_or_else(|| anyhow::anyhow!("the world file has no {key}"))
        };
        let id = value("id")?;
        let anchor: u64 = value("anchor")?.parse()?;
        let start: u32 = value("start")?.parse()?;
        let weather: u32 = value("weather")?.parse()?;
        if id.len() != 32
            || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || u64::from(start) >= DAY
        {
            anyhow::bail!("invalid stored world metadata");
        }
        tx.commit()?;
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
        }
    }

    /// Bucket 0's `romevi:world` with the owner's `settings`, at the wall-clock second `wall`.
    #[cfg(test)]
    pub fn event(&self, settings: Settings, wall: u64) -> Result<Event, Error> {
        let place = crate::world::routing::Place {
            bucket: 0,
            sky: self.sky(wall),
            population: true,
        };
        self.event_in(settings, &place, wall)
    }

    /// `romevi:world` for a game in `place` (its bucket's clock, weather and population), with
    /// the owner's `settings`, sent at the wall-clock second `wall` (its revision).
    pub fn event_in(
        &self,
        settings: Settings,
        place: &crate::world::routing::Place,
        wall: u64,
    ) -> Result<Event, Error> {
        let (crowd, traffic) = if place.population {
            (settings.crowd, settings.traffic)
        } else {
            (0.0, 0.0)
        };
        let mut world = serde_json::json!({
            "schema": 2,
            "id": self.id,
            "seconds": place.sky.seconds,
            "weather": place.sky.weather,
            "revision": wall,
            "crowd": crowd,
            "traffic": traffic,
            "telemetry": settings.telemetry,
        });
        if place.bucket != 0 {
            world["bucket"] = place.bucket.into();
        }
        if place.sky.frozen {
            world["frozen"] = true.into();
        }
        Event::new("romevi:world", vec![world])
    }
}

/// What the server's owner sets for every game, from the convars: `population_crowd` and
/// `population_traffic` (0 to 1.5, 1 the game's own density; they replace the player's own
/// density setting on this server) and `telemetry` (on unless `0`, `false` or `off`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    pub crowd: f32,
    pub traffic: f32,
    pub telemetry: bool,
}

impl Settings {
    pub(crate) fn from_convars(convars: &std::collections::BTreeMap<String, String>) -> Self {
        let population = |name: &str| {
            convars
                .get(name)
                .and_then(|value| value.trim().parse::<f32>().ok())
                .filter(|value| value.is_finite())
                .map_or(DEFAULT_POPULATION, |value| value.clamp(0.0, MAX_POPULATION))
        };
        Self {
            crowd: population("population_crowd"),
            traffic: population("population_traffic"),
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
                telemetry: true
            }
        );
        let set = Settings::from_convars(&convars(&[
            ("population_crowd", "0.25"),
            ("population_traffic", "9"),
            ("telemetry", "off"),
        ]));
        assert_eq!((set.crowd, set.traffic, set.telemetry), (0.25, 1.5, false));
        let odd = Settings::from_convars(&convars(&[
            ("population_crowd", "lots"),
            ("population_traffic", "-1"),
            ("telemetry", "1"),
        ]));
        assert_eq!((odd.crowd, odd.traffic, odd.telemetry), (1.0, 0.0, true));
        let service = Service::open(Path::new(":memory:"), None, 0).unwrap();
        let event = service.event(set, 0).unwrap();
        let state = romevi_session::shared_world::Environment::parse(&event.args[0]).unwrap();
        assert_eq!(state.population(), (0.25, 1.5));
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
    fn a_world_file_keeps_its_id_and_weather_across_opens() {
        let wall = crate::app::hub::wall_clock();
        let path = std::env::temp_dir().join(format!(
            "romevi-world-test-{}-{wall}.sqlite",
            std::process::id(),
        ));
        let remove = || {
            for suffix in ["", "-wal", "-shm"] {
                let mut name = path.clone().into_os_string();
                name.push(suffix);
                let _ = std::fs::remove_file(name);
            }
        };
        remove();
        let first = Service::open(&path, Some(12), wall).unwrap();
        let second = Service::open(&path, None, wall + 1).unwrap();
        remove();
        assert_eq!(first.id, second.id);
        assert_eq!(first.id.len(), 32);
        assert_eq!(second.weather, 12);
        assert_eq!(first.anchor, second.anchor);
    }
}
