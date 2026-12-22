// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events, the server's side of them: the owner's settings read for the
//! rules, the games' packets handed to them, the zones, and what `status` says.
use std::collections::BTreeMap;
use std::time::Duration;

use romevi_session::Error;
use romevi_session::packet::EventReport;

use crate::app::{Hub, Requester};
use crate::config::EventZone;
pub(crate) use crate::world::events::Added;
use crate::world::events::{
    DEFAULT_COOLDOWN, DEFAULT_ENTITIES, DEFAULT_LIMIT, DEFAULT_SPACING, Rules, Start,
};
use crate::world::rules::events::EventSettings;

impl Hub {
    /// The owner's settings for the street events.
    pub(crate) fn event_settings(&self) -> EventSettings {
        let features = self.features();
        let read = |name: &str, default: u64| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<u64>().ok())
                .unwrap_or(default)
        };
        EventSettings {
            rules: Rules {
                on: features.world_events,
                limit: read("world_event_limit", DEFAULT_LIMIT) as usize,
                spacing: read("world_event_spacing", DEFAULT_SPACING) as f32,
                cooldown: Duration::from_secs(read("world_event_cooldown", DEFAULT_COOLDOWN)),
                entities: read("world_event_entities", DEFAULT_ENTITIES) as u16,
            },
            features,
        }
    }

    /// What `member`'s game says of the street events.
    pub(crate) fn event_report(
        &self,
        member: &Requester,
        report: &EventReport,
    ) -> Result<(), Error> {
        let moment = self.moment();
        match report {
            EventReport::Support { supported } => {
                self.world(|world| world.event_support(member, *supported));
                Ok(())
            }
            EventReport::Started {
                reference,
                program,
                entry,
            } => {
                let start = Start {
                    reference: *reference,
                    program: *program,
                    entry: *entry,
                };
                let settings = self.event_settings();
                self.decide(|world| world.event_started(member, start, &settings, moment))
            }
            EventReport::Ended { reference } => {
                self.decide(|world| world.event_ended(member, *reference, moment))
            }
            EventReport::Share {
                event,
                entities,
                claims,
            } => {
                let settings = self.event_settings();
                let shared = (*event, entities.as_slice(), claims.as_slice());
                self.decide(|world| world.event_shared(member, shared, &settings, moment))
            }
            EventReport::Seats { event, seats } => {
                self.decide(|world| world.event_seated(member, *event, seats, moment))
            }
        }
    }

    /// Keep the part of the map `zone` free of the game's street events; what that did.
    pub(crate) fn add_event_zone(&self, zone: EventZone) -> Added {
        self.world(|world| world.event_zones.add(zone))
    }

    /// Take the zone `name` back; whether there was one.
    pub(crate) fn remove_event_zone(&self, name: &str) -> bool {
        self.world(|world| world.event_zones.remove(name))
    }

    /// The street events for `status`: how many run in each bucket and whose games host them,
    /// the starts refused so far by reason, and the games that cannot host. None while they are
    /// off and nothing ran.
    pub(crate) fn event_lines(&self) -> Vec<String> {
        let (on, now) = (self.features().world_events, self.moment().now);
        self.world(|world| {
            let mut lines = Vec::new();
            let mut buckets: BTreeMap<u32, Vec<String>> = BTreeMap::new();
            for (id, running) in world.world_events.running() {
                let host = world.name(running.host);
                let seconds = now.saturating_duration_since(running.started).as_secs();
                let line = format!("{id} {} ({host}, {seconds} s)", running.program.name);
                buckets.entry(running.bucket).or_default().push(line);
            }
            for (bucket, events) in &buckets {
                lines.push(format!("bucket {bucket}: {}", events.join(", ")));
            }
            if on && lines.is_empty() {
                lines.push("on, none runs".to_owned());
            }
            let refused: Vec<String> = world
                .world_events
                .refusals()
                .map(|(why, count)| format!("{} {count}", why.name()))
                .collect();
            if !refused.is_empty() {
                lines.push(format!("starts refused: {}", refused.join(", ")));
            }
            let unsupported = world.world_events.unsupported();
            if on && unsupported > 0 {
                lines.push(format!("games that cannot host: {unsupported}"));
            }
            lines
        })
    }
}
