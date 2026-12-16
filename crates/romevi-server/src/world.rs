// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::{Error, resource::Event};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) struct Service { weather: u32 } // B-f §6.1 Service
pub(crate) fn now() -> u64 { todo!("B-f §6.2 now") }
impl Service { // B-f stub
    pub fn open(path: &Path, weather: Option<u32>) -> anyhow::Result<Self> { todo!("B-f §6.3 open") }
    fn seconds_at(&self, wall: u64) -> u32 { todo!("B-f §6.4 seconds_at") }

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

    pub fn event_in(&self, settings: Settings, place: &crate::buckets::Place) -> Result<Event, Error> { todo!("B-f §6.5 event_in") }
} // B-f stub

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
#[cfg(test)] // B-f stub
mod tests { // B-f stub
    use super::*; // B-f stub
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
} // B-f stub
