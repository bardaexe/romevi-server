// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the world's rules are given of the owner's settings (the convars), read for each call.
use std::time::Duration;

use crate::app::Hub;
use crate::config::EventZone;
use crate::world::buckets::{
    DEFAULT_IDLE, MAX_WEATHER_CHANGE_SECONDS, MainSky, RESOURCES_SET_WEATHER_TIME,
};
use crate::world::entities::{self, limits::Limits};
pub(crate) use crate::world::events::Added;
use crate::world::fights;
use crate::world::rules::blasts::Timing;
use crate::world::rules::peds::ResourceLimits;
use crate::world::sight;
use crate::world::streets::{
    DEFAULT_CELL_PARKED, DEFAULT_CELL_PEDS, DEFAULT_CELL_VEHICLES, DEFAULT_PLAYER_PARKED,
    DEFAULT_PLAYER_PEDS, DEFAULT_PLAYER_VEHICLES,
};

impl Hub {
    /// Keep the part of the map `zone` free of the game's street events; what that did.
    pub(crate) fn add_event_zone(&self, zone: EventZone) -> Added {
        self.world(|world| world.event_zones.add(zone))
    }

    /// Take the zone `name` back; whether there was one.
    pub(crate) fn remove_event_zone(&self, name: &str) -> bool {
        self.world(|world| world.event_zones.remove(name))
    }

    /// The hit-rewind window: `hit_rewind_ms` (0 to 1000), 200 when not set.
    pub(crate) fn rewind_window(&self) -> u32 {
        self.convars
            .read()
            .ok()
            .and_then(|convars| convars.get("hit_rewind_ms")?.trim().parse::<u32>().ok())
            .map_or(fights::DEFAULT_REWIND_MS, |ms| {
                ms.min(fights::MAX_REWIND_MS)
            })
    }

    /// The settings of sight and of the cover checks (`crate::world::sight`): each as the owner
    /// set it, its default otherwise (a `hit_cover` word it does not take is its default too).
    pub(crate) fn sight_settings(&self) -> sight::Settings {
        let Ok(convars) = self.convars.read() else {
            return sight::Settings::default();
        };
        let read = |name: &str| convars.get(name).map(|value| value.trim());
        let whole = |name: &str, default: u64, (low, high): (u64, u64)| {
            read(name)
                .and_then(|value| value.parse::<u64>().ok())
                .map_or(default, |value| value.clamp(low, high))
        };
        let metres = |name: &str, default: f64, high: f64| {
            read(name)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite())
                .map_or(default, |value| value.clamp(0.0, high)) as f32
        };
        sight::Settings {
            on: read("visibility")
                .and_then(crate::config::switch)
                .unwrap_or(true),
            lookahead: Duration::from_millis(whole(
                "visibility_lookahead_ms",
                sight::DEFAULT_LOOKAHEAD_MS,
                (0, sight::MAX_LOOKAHEAD_MS),
            )),
            margin: metres(
                "visibility_margin",
                sight::DEFAULT_MARGIN,
                sight::MAX_MARGIN,
            ),
            hold: Duration::from_millis(whole(
                "visibility_hold_ms",
                sight::DEFAULT_HOLD_MS,
                (0, sight::MAX_HOLD_MS),
            )),
            near: metres("visibility_near", sight::DEFAULT_NEAR, sight::MAX_NEAR),
            rays: whole(
                "visibility_rays",
                sight::DEFAULT_RAYS,
                (sight::MIN_RAYS, sight::MAX_RAYS),
            ) as u32,
            hit_cover: read("hit_cover")
                .and_then(sight::HitCover::parse)
                .unwrap_or_default(),
        }
    }

    /// When a blast is judged: now, and the hit-rewind window a burn's history is read with.
    pub(crate) fn blast_timing(&self) -> Timing {
        Timing {
            moment: self.moment(),
            window: self.rewind_window(),
            sight: self.sight_settings(),
        }
    }

    /// A time the owner sets in seconds with convar `name` (0: for ever), `default` when not
    /// set.
    pub(crate) fn seconds(&self, name: &str, default: Duration) -> Option<Duration> {
        let set = self
            .convars
            .read()
            .ok()
            .and_then(|convars| convars.get(name)?.trim().parse::<u64>().ok());
        match set {
            Some(0) => None,
            Some(seconds) => Some(Duration::from_secs(seconds)),
            None => Some(default),
        }
    }

    /// How long an abandoned vehicle stays (`vehicle_abandon_seconds`, 600 when not set) and a
    /// dead ped (`ped_dead_remove_seconds`, 60); 0 for ever.
    pub(crate) fn lifetimes(&self) -> entities::Lifetimes {
        entities::Lifetimes {
            abandon: self.seconds("vehicle_abandon_seconds", entities::DEFAULT_ABANDON),
            dead: self.seconds("ped_dead_remove_seconds", entities::DEFAULT_DEAD),
            streets: self.street_limits(),
        }
    }

    /// How many entities, and peds, one resource may have in the world:
    /// `resource_entity_limit` and `resource_ped_limit`.
    pub(crate) fn resource_limits(&self) -> ResourceLimits {
        let read = |name: &str| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<usize>().ok())
        };
        ResourceLimits {
            entities: read("resource_entity_limit").unwrap_or(entities::DEFAULT_RESOURCE_LIMIT),
            peds: read("resource_ped_limit").unwrap_or(entities::DEFAULT_RESOURCE_PEDS),
        }
    }

    /// How full the streets may be: the owner's limits, scaled by the population they set.
    pub(crate) fn street_limits(&self) -> Limits {
        let world = self.world_settings();
        let read = |name: &str, default: u16| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<u16>().ok())
                .unwrap_or(default)
        };
        let scaled = |n: u16, by: f32| (f32::from(n) * by).round() as u16;
        Limits {
            cell_peds: scaled(read("street_cell_peds", DEFAULT_CELL_PEDS), world.crowd),
            cell_vehicles: scaled(
                read("street_cell_vehicles", DEFAULT_CELL_VEHICLES),
                world.traffic,
            ),
            cell_parked: scaled(
                read("street_cell_parked", DEFAULT_CELL_PARKED),
                world.traffic,
            ),
            player_peds: read("street_player_peds", DEFAULT_PLAYER_PEDS),
            player_vehicles: read("street_player_vehicles", DEFAULT_PLAYER_VEHICLES),
            player_parked: read("street_player_parked", DEFAULT_PLAYER_PARKED),
            closed: false,
        }
    }

    /// How long a bucket nobody is in stays open: `routing_bucket_idle_seconds`, 300 when not
    /// set; none (0) for ever.
    pub(crate) fn bucket_idle(&self) -> Option<Duration> {
        self.seconds("routing_bucket_idle_seconds", DEFAULT_IDLE)
    }

    /// How long a bucket's weather takes to change when a resource gives no time:
    /// `weather_change_seconds` (0 to 600), at once when not set.
    pub(crate) fn weather_change(&self) -> Duration {
        let seconds = self
            .convars
            .read()
            .ok()
            .and_then(|convars| {
                convars
                    .get("weather_change_seconds")?
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(0);
        Duration::from_secs(seconds.min(MAX_WEATHER_CHANGE_SECONDS))
    }

    /// Who has bucket 0's weather and time: resources when the owner turned
    /// `resources_set_weather_time` on, the server otherwise (and when not set).
    pub(crate) fn main_sky(&self) -> MainSky {
        let on = self
            .convars
            .read()
            .ok()
            .and_then(|convars| crate::config::switch(convars.get(RESOURCES_SET_WEATHER_TIME)?))
            .unwrap_or(false);
        if on {
            MainSky::Resources
        } else {
            MainSky::Servers
        }
    }
}
