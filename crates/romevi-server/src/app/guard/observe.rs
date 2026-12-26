// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the anti-cheat is told: the players' samples and connections, their packets and what
//! became of those, what the server orders their games, and what became of their seats. While
//! nobody listens nothing is made ready.
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_guard_api::Fact;
use romevi_guard_api::facts::{Refusal, Stage, effect, name_key};
use romevi_session::entity::{EntityId, Report};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;
use romevi_session::state::Sync;
use romevi_session::{Error, Order, PlayerId};

use crate::app::{Hub, Lobby};
use crate::guard::functions;
use crate::guard::holds::{About, Key};
use crate::guard::orders::{self, Meaning};
use crate::guard::rates::Lane;
use crate::guard::samples::Sample;
use crate::world::vehicles;

impl Hub {
    /// Tells the anti-cheat `fact` about `player`, when one runs.
    pub(crate) fn observe(&self, player: u64, fact: &Fact) {
        if self.guard.feed.is_open() {
            let at = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.guard.feed.put(fact.observed(player, at));
        }
    }

    pub(crate) fn observe_all(&self, facts: Vec<About>) {
        for (player, fact) in facts {
            self.observe(player, &fact);
        }
    }

    /// The server did something with these effects to `player`.
    pub(crate) fn observe_effects(&self, player: PlayerId, effects: u32, place: Option<[f32; 3]>) {
        self.observe(player.get(), &orders::expected(effects, place));
    }

    /// `order` goes to `player`'s game: what it does to them.
    pub(crate) fn observe_order(&self, player: u64, order: &Order) {
        for meaning in orders::meaning(player, order) {
            match meaning {
                Meaning::Fact(fact) => self.observe(player, &fact),
                Meaning::Holds(key, effects) => {
                    let news = self.guard.holds().set(player, key, effects);
                    self.observe_all(news.into_iter().collect());
                }
            }
        }
    }

    /// What a rule decided goes out: orders to single games, and to every game.
    pub(crate) fn observe_orders(&self, orders: &[(PlayerId, Order)], everyone: &[Order]) {
        for (player, order) in orders {
            self.observe_order(player.get(), order);
        }
        for (by, moved) in everyone.iter().filter_map(orders::moved) {
            let news = self.guard.holds().moved(by, &moved);
            self.observe_all(news);
        }
    }

    /// A resource did something with these effects to shared entity `id`: to who sits in it and
    /// to the game that simulates it.
    pub(crate) fn observe_entity(&self, id: EntityId, effects: u32, place: Option<[f32; 3]>) {
        if !self.guard.feed.is_open() {
            return;
        }
        let concerned: BTreeSet<PlayerId> = self
            .with_entity(id, |entity| {
                let riders = entity.seats.values().copied();
                riders.chain(entity.simulator).collect()
            })
            .unwrap_or_default();
        for player in concerned {
            self.observe_effects(player, effects | effect::VEHICLE, place);
        }
    }

    /// Tells what resources made of vehicles, and what they fastened, to those it concerns now:
    /// asked when either changes, when somebody gets in or out or another game simulates one, and
    /// once a second.
    pub(crate) fn observe_held(&self) {
        if !self.guard.feed.is_open() {
            return;
        }
        let held = self.world(|world| world.held_for());
        let effects = held.into_iter().map(|(player, held)| {
            let mut effects = effect::VEHICLE;
            for (on, does) in [
                (held.frozen, effect::FROZEN),
                (held.unharmed, effect::INVINCIBLE),
                (
                    held.fastened,
                    effect::MOVES | effect::VELOCITY | effect::COLLISION,
                ),
                (held.tuned, effect::VELOCITY),
            ] {
                effects |= if on { does } else { 0 };
            }
            (player.get(), effects)
        });
        let effects: BTreeMap<u64, u32> = effects.collect();
        let (before, news) = {
            let mut holds = self.guard.holds();
            let before = holds.of(Key::Vehicle);
            (before, holds.whole(Key::Vehicle, &effects))
        };
        self.observe_all(news);
        // What was moving faster goes on rolling a while.
        let moving = |all: &BTreeMap<u64, u32>, player: &u64| {
            all.get(player)
                .is_some_and(|effects| effects & effect::VELOCITY != 0)
        };
        for player in before.keys() {
            if moving(&before, player) && !moving(&effects, player) {
                let rolling = effect::VELOCITY | effect::VEHICLE;
                self.observe_effects(PlayerId::new(*player), rolling, None);
            }
        }
    }

    /// Whether what a rule decided changes whom held vehicles and fastened entities concern.
    pub(crate) fn held_changed(everyone: &[Order], resources: &[(u64, Event)]) -> bool {
        let riding = [vehicles::ENTERED, vehicles::LEFT, vehicles::SIMULATOR];
        everyone
            .iter()
            .any(|order| matches!(order, Order::Fastened(_)))
            || resources
                .iter()
                .any(|(_, event)| riding.contains(&event.name.as_str()))
    }

    /// What became of `id`'s seat.
    pub(crate) fn observe_seat(&self, id: PlayerId, stage: Stage) {
        if !self.guard.feed.is_open() {
            return;
        }
        let Some((connection, profile, account)) = self.world(|world| {
            let seat = world.seats.get(&id)?;
            let profile = crate::identity::temporary::lasting(seat.profile);
            Some((seat.connection, profile, seat.account.clone()))
        }) else {
            return;
        };
        let fact = Fact::Seat {
            stage,
            connection: connection as u32,
            account: profile.unwrap_or_default(),
            test: self.test_session(account.as_deref()),
        };
        self.observe(id.get(), &fact);
    }

    /// Whether `account` plays in one of ROME VI's own test sessions here: its join ticket says
    /// so, signed by the portal, and names this server.
    pub(crate) fn test_session(&self, account: Option<&str>) -> bool {
        let ours = self.portal_id.read().unwrap_or_else(|e| e.into_inner());
        let named = account
            .zip(self.accounts.get())
            .and_then(|(account, accounts)| accounts.names.tests.server_of(account));
        named.is_some() && named == *ours
    }

    /// The sample in `sync`, which the world took or not just now: read under its lock, and only
    /// while someone listens.
    pub(crate) fn sample_of(
        &self,
        world: &Lobby,
        id: PlayerId,
        sync: &Sync,
        now: Instant,
    ) -> Option<Sample> {
        if !self.guard.feed.is_open() {
            return None;
        }
        let kept = world.players.get(&id).and_then(|player| player.motion);
        Some(Sample {
            now,
            sequence: sync.sequence,
            pose: sync.sample.and_then(|sample| sample.unpack().ok()),
            taken: kept.is_some_and(|motion| motion.sequence == sync.sequence),
            kept_health: world.seats.get(&id)?.standing.health().0,
        })
    }

    /// `id`'s sample, the entities it reported with it, and the players it was shown in return.
    pub(crate) fn observe_sample(
        &self,
        id: PlayerId,
        sample: Option<Sample>,
        reports: &[Report],
        shown: &[(PlayerId, f32)],
    ) {
        let Some(sample) = sample else {
            return;
        };
        let id = id.get();
        let facts = {
            let mut samples = self.guard.samples();
            let mut facts = samples.sample(id, sample, reports);
            facts.extend(samples.shown(id, shown.iter().map(|(other, _)| other.get())));
            facts
        };
        for fact in facts {
            self.observe(id, &fact);
        }
    }

    /// How the connection of `id` does, once a second; its round trip is read only then.
    pub(crate) fn observe_link(
        &self,
        id: PlayerId,
        now: Instant,
        round_trip: impl FnOnce() -> Option<Duration>,
    ) {
        if !self.guard.feed.is_open() {
            return;
        }
        let link = self.guard.samples().link(id.get(), now, round_trip);
        if let Some(link) = link {
            self.observe(id.get(), &link);
        }
    }

    /// A packet of `id`'s game was handled: the server's own (`body`) as it came, and one that
    /// was not taken with its reason and `size`.
    pub(crate) fn observe_packet(
        &self,
        id: PlayerId,
        body: Option<&[u8]>,
        (size, handled): (usize, &Result<(), Error>),
    ) {
        if !self.guard.feed.is_open() {
            return;
        }
        if let Some(body) = body {
            let body = body.to_vec();
            self.observe(id.get(), &Fact::Packet { body });
        }
        if let Err(error) = handled {
            let reason = match error {
                Error::Rate => Refusal::Rate,
                Error::BadFrame => Refusal::Form,
                Error::Key => Refusal::NotTheirs,
                _ => Refusal::Other,
            };
            let size = u32::try_from(size).unwrap_or(u32::MAX);
            self.observe(id.get(), &Fact::Refused { reason, size });
        }
    }

    /// The packets that are the anti-cheat's: words from the player's PC, and what in-game code
    /// did. Past their rate they are dropped. None for any other packet.
    pub(crate) fn guard_packet(&self, id: PlayerId, packet: &ToServer) -> Option<()> {
        use romevi_session::guard::{MAX_EFFECTS_PER_SECOND, MAX_NOTES_PER_SECOND, unwrap};
        let within = |lane, most| {
            let now = Instant::now();
            self.guard.rates().take(id.get(), lane, now, most)
        };
        match packet {
            ToServer::GuardNote { data } => {
                if within(Lane::Notes, MAX_NOTES_PER_SECOND)
                    && let Some(body) = unwrap(data)
                {
                    self.observe(id.get(), &Fact::Note { body });
                }
            }
            ToServer::ScriptEffect { resource, effects } => {
                if within(Lane::Effects, MAX_EFFECTS_PER_SECOND) {
                    let effects = romevi_natives::effects::Effects::from_bits(*effects);
                    let running = self.guard.functions().running(id.get(), resource);
                    let fact = Fact::ScriptEffect {
                        resource: name_key(resource),
                        effects: functions::told(effects),
                        running,
                    };
                    self.observe(id.get(), &fact);
                }
            }
            _ => return None,
        }
        Some(())
    }
}
