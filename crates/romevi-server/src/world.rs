// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::{Error, resource::Event};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) struct Service {
    id: String,
    anchor: u64,
    start: u32,
    weather: u32,
}
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}
impl Service {
    pub fn open(path: &Path, weather: Option<u32>) -> anyhow::Result<Self> {
        let mut db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS world_metadata (key TEXT PRIMARY KEY,value TEXT NOT NULL);")?;
        let tx = db.transaction()?;
        let id: Option<String> = tx
            .query_row(
                "SELECT value FROM world_metadata WHERE key='id'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if id.is_none() {
            let mut random = [0; 16];
            getrandom::fill(&mut random)
                .map_err(|error| anyhow::anyhow!("world identifier: {error}"))?;
            let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            for (key, value) in [
                ("id", id),
                ("anchor", now().to_string()),
                ("start", "43200".into()),
                ("weather", "0".into()),
            ] {
                tx.execute(
                    "INSERT INTO world_metadata(key,value) VALUES (?,?)",
                    params![key, value],
                )?;
            }
        }
        if let Some(weather) = weather {
            tx.execute(
                "UPDATE world_metadata SET value=? WHERE key='weather'",
                [weather.to_string()],
            )?;
        }
        let read = |key: &str| -> rusqlite::Result<String> {
            tx.query_row(
                "SELECT value FROM world_metadata WHERE key=?",
                [key],
                |row| row.get(0),
            )
        };
        let id = read("id")?;
        let anchor = read("anchor")?.parse()?;
        let start = read("start")?.parse()?;
        let weather = read("weather")?.parse()?;
        anyhow::ensure!(
            id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) && start < 86400,
            "invalid stored world metadata"
        );
        tx.commit()?;
        Ok(Self {
            id,
            anchor,
            start,
            weather,
        })
    }
    fn seconds_at(&self, wall: u64) -> u32 {
        let elapsed = wall.saturating_sub(self.anchor) % 86400;
        u32::try_from((u64::from(self.start) + elapsed * 30) % 86400).unwrap_or(0)
    }

    /// The world's clock and weather now: bucket 0's (`crate::buckets`).
    pub fn sky(&self) -> crate::buckets::Sky {
        crate::buckets::Sky {
            seconds: self.seconds_at(now()),
            weather: self.weather,
            frozen: false,
        }
    }

    /// Bucket 0's `romevi:world` with the owner's `settings`.
    #[cfg(test)]
    pub fn event(&self, settings: Settings) -> Result<Event, Error> {
        let place = crate::buckets::Place {
            bucket: 0,
            sky: self.sky(),
            population: true,
        };
        self.event_in(settings, &place)
    }

    /// What a game in `place` (its routing bucket: its clock, weather and population) is sent,
    /// with the owner's `settings`, as the event `romevi:world` (schema 2; the push stream sends
    /// it when it opens, every minute, when the settings change and when the bucket or its
    /// settings do). A bucket other than 0 adds `bucket`, a stopped clock `frozen`; a bucket
    /// without population has no crowd and no traffic.
    pub fn event_in(
        &self,
        settings: Settings,
        place: &crate::buckets::Place,
    ) -> Result<Event, Error> {
        let wall = now();
        let (crowd, traffic) = if place.population {
            (settings.crowd, settings.traffic)
        } else {
            (0.0, 0.0)
        };
        let mut state = serde_json::json!({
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
            state["bucket"] = place.bucket.into();
        }
        if place.sky.frozen {
            state["frozen"] = true.into();
        }
        Event::new("romevi:world", vec![state])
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
                .map_or(1.0, |value| {
                    value.clamp(0.0, romevi_session::shared_world::MAX_POPULATION)
                })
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
        let service = Service::open(Path::new(":memory:"), None).unwrap();
        let event = service.event(set).unwrap();
        let state = romevi_session::shared_world::Environment::parse(&event.args[0]).unwrap();
        assert_eq!(state.population(), (0.25, 1.5));
        assert!(!state.telemetry);
    }
    #[test]
    fn clock_advances_from_server_anchor_and_wraps_at_midnight() {
        let mut service = Service::open(Path::new(":memory:"), None).unwrap();
        service.anchor = 100;
        service.start = 86390;
        assert_eq!(service.seconds_at(101), 20);
        assert_eq!(service.seconds_at(99), 86390);
    }
    #[test]
    fn independent_world_identity_survives_restart() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "romevi-world-{}.sqlite",
            u64::from_le_bytes(random)
        ));
        let first = Service::open(&path, Some(12)).unwrap();
        let second = Service::open(&path, None).unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(second.weather, 12);
        drop(first);
        drop(second);
        std::fs::remove_file(path).unwrap();
    }
}
