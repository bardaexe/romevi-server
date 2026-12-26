// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events, the server's side of them: the owner's settings read for the
//! rules, the games' packets handed to them, the zones, and what `status` says.
use std::collections::BTreeMap;
use std::time::Duration;

use romevi_session::packet::EventReport;
use romevi_session::{Error, PlayerId};

use crate::app::{Hub, Requester};
use crate::config::EventZone;
use crate::world::decisions::Decisions;
pub(crate) use crate::world::events::{Added, OWNER};
use crate::world::events::{
    DEFAULT_COOLDOWN, DEFAULT_ENTITIES, DEFAULT_LIMIT, DEFAULT_REWARD_LIMIT, DEFAULT_SPACING,
    EndReason, Program, Reward, Rules, Start, by_name, every, of,
};
use crate::world::rules::events::{EventAsked, EventSettings};

/// An event as resources name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) id: u32,
    pub(crate) name: &'static str,
    pub(crate) kind: &'static str,
}

impl Named {
    fn new(id: u32, program: &'static Program) -> Self {
        Self {
            id,
            name: program.name,
            kind: program.kind.name(),
        }
    }
}

/// What resources read of an event that runs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EventView {
    pub(crate) host: u64,
    pub(crate) bucket: u32,
    /// The middle of its entities; where its host stood until it has any.
    pub(crate) position: [f32; 3],
    pub(crate) entities: Vec<u32>,
    pub(crate) players: Vec<u64>,
}

/// Every event the server knows: its name, its kind, and whether it may run.
pub(crate) fn names() -> Vec<(&'static str, &'static str, bool)> {
    every()
        .iter()
        .map(|program| (program.name, program.kind.name(), program.available()))
        .collect()
}

/// The middle of the places of `own`; none when there are none.
fn middle(own: &[(u32, [f32; 3])]) -> Option<[f32; 3]> {
    let count = own.len() as f32;
    let along = |axis: usize| own.iter().map(|(_, at)| at[axis]).sum::<f32>() / count;
    (!own.is_empty()).then(|| std::array::from_fn(along))
}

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
            models: self.model_rules(),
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
                let asked =
                    self.in_turn(|world| world.event_started(member, start, &settings, moment));
                if let Some(asked) = asked {
                    self.ask_event(asked);
                }
                Ok(())
            }
            EventReport::Ended { reference } => {
                self.decide_in_turn(|world| world.event_ended(member, *reference, moment))
            }
            EventReport::Share {
                event,
                entities,
                claims,
            } => {
                let settings = self.event_settings();
                let shared = (*event, entities.as_slice(), claims.as_slice());
                self.decide_in_turn(|world| world.event_shared(member, shared, &settings, moment))
            }
            EventReport::Seats { event, seats } => {
                self.decide_in_turn(|world| world.event_seated(member, *event, seats, moment))
            }
        }
    }

    /// The resources are asked whether an event may start (`WorldEvent.OnStarting`); without any
    /// it starts at once, and with their queue full it does not.
    fn ask_event(&self, asked: EventAsked) {
        match self.resources.get() {
            Some(service) => {
                if !service.event(asked) {
                    self.settle_event(asked.id, false);
                }
            }
            None => self.settle_event(asked.id, true),
        }
    }

    /// The resources answered: event `id` runs, or its game is told to end it.
    pub(crate) fn settle_event(&self, id: u32, allowed: bool) {
        let (settings, moment) = (self.event_settings(), self.moment());
        self.in_turn(|world| ((), world.event_settled(id, allowed, &settings, moment)));
    }

    /// The event the `amount` of cash `player` gains now is from, if they take part in one, with
    /// how much of it `world_event_reward_limit` allows. That much waits until
    /// [`Hub::event_reward_settled`].
    pub(crate) fn event_reward(&self, player: PlayerId, amount: i64) -> Option<Reward> {
        let limit = self
            .convars
            .read()
            .ok()
            .and_then(|convars| {
                let limit = convars.get("world_event_reward_limit")?;
                limit.trim().parse::<u64>().ok()
            })
            .unwrap_or(DEFAULT_REWARD_LIMIT);
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let now = self.moment().now;
        self.world(|world| world.world_events.reward(player, amount, limit, now))
    }

    /// The `amount` of event `id` that waited for `player` was `paid`, or refused.
    pub(crate) fn event_reward_settled(&self, id: u32, player: PlayerId, amount: i64, paid: bool) {
        self.world(|world| {
            world.world_events.reward_settled(id, player, amount, paid);
        });
    }

    /// The events that run, by id.
    pub(crate) fn running_events(&self) -> Vec<Named> {
        self.world(|world| {
            let running = world.world_events.running();
            running
                .map(|(id, running)| Named::new(id, running.program))
                .collect()
        })
    }

    /// Event `id` by name: one that runs, waits for the resources or was over lately.
    pub(crate) fn event_named(&self, id: u32) -> Option<Named> {
        let program = self.world(|world| world.world_events.program_of(id))?;
        Some(Named::new(id, program))
    }

    /// Event `id` as it is now, while it runs.
    pub(crate) fn event_view(&self, id: u32) -> Option<EventView> {
        self.world(|world| {
            let running = world.world_events.get(id)?;
            let own: Vec<(u32, [f32; 3])> = of(&world.entities, id)
                .map(|entity| (entity.id.get(), entity.position()))
                .collect();
            Some(EventView {
                host: running.host.get(),
                bucket: running.bucket,
                position: middle(&own).unwrap_or(running.at),
                entities: own.iter().map(|(entity, _)| *entity).collect(),
                players: running.parts.keys().map(|player| player.get()).collect(),
            })
        })
    }

    /// End event `id`; whether it ran.
    pub(crate) fn cancel_event(&self, id: u32) -> bool {
        let moment = self.moment();
        self.in_turn(|world| {
            let mut decisions = Decisions::default();
            let ran = world.world_events.get(id).is_some()
                && world.end_event(id, EndReason::Cancelled, moment, &mut decisions);
            (ran, decisions)
        })
    }

    /// `resource` keeps the event `name` from starting, or takes that back; whether there is one.
    pub(crate) fn allow_event(&self, resource: &str, name: &str, allowed: bool) -> bool {
        let Some(program) = by_name(name) else {
            return false;
        };
        self.world(|world| {
            world
                .world_events
                .set_allowed(resource, program.hash, allowed);
        });
        true
    }

    /// Keep the part of the map `zone`, `whose` own, free of the game's street events; what that
    /// did.
    pub(crate) fn add_event_zone(&self, whose: &str, zone: EventZone) -> Added {
        self.world(|world| world.event_zones.add(whose, zone))
    }

    /// Take `whose` zone `name` back; whether there was one.
    pub(crate) fn remove_event_zone(&self, whose: &str, name: &str) -> bool {
        self.world(|world| world.event_zones.remove(whose, name))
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
