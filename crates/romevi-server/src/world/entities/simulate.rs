// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which game simulates each entity, and what their reports may change.

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::PlayerId;
use romevi_session::entity::{EntityId, Kind, PackedBody, Report, Take, ped, ped_flag, status};

use super::bounds::{Receipt, Reported};
use super::limits::{Lane, Limits};
use super::*;

/// The engine health of a wreck, as the game has it.
const WRECKED_ENGINE: i16 = -4000;

/// What one game simulates, as a round of [`Registry::maintain`] counts it: everything, and the
/// streets' own by lane.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Load {
    pub(super) all: usize,
    pub(super) peds: usize,
    pub(super) vehicles: usize,
    pub(super) parked: usize,
}

impl Load {
    /// Count `entity` in (`by` 1) or out (`by` -1).
    pub(super) fn add(&mut self, entity: &Entity, by: isize) {
        let step = |n: &mut usize| *n = n.saturating_add_signed(by);
        step(&mut self.all);
        if entity.ambient() {
            match entity.lane() {
                Some(Lane::Walking) => step(&mut self.peds),
                Some(Lane::Driving) => step(&mut self.vehicles),
                Some(Lane::Parked) => step(&mut self.parked),
                None => {}
            }
        }
    }

    /// How many of `lane` it simulates.
    fn of(&self, lane: Lane) -> usize {
        match lane {
            Lane::Walking => self.peds,
            Lane::Driving => self.vehicles,
            Lane::Parked => self.parked,
        }
    }
}

impl Registry {
    /// What `player`'s game simulates.
    pub(crate) fn simulated_by(&self, player: PlayerId) -> Vec<EntityId> {
        self.simulating
            .get(&player)
            .map(|ids| ids.iter().copied().collect())
            .unwrap_or_default()
    }

    /// The games each entity is never shown to (the resources' marks): from the next round of
    /// [`Registry::maintain`] on none of them simulates it. A player who drives a vehicle
    /// simulates it all the same.
    pub(crate) fn withhold(&mut self, withheld: BTreeMap<EntityId, BTreeSet<PlayerId>>) {
        self.withheld = withheld;
    }

    /// Whether `player`'s game is never shown `id`, or what is simulated with it.
    fn withheld_from(&self, id: EntityId, player: PlayerId) -> bool {
        !self.withheld.is_empty()
            && self.unit_of(id).iter().any(|member| {
                self.withheld
                    .get(member)
                    .is_some_and(|from| from.contains(&player))
            })
    }

    /// Give `id` to `simulator` now (a new generation), as the registry does on its own.
    pub(crate) fn hand(&mut self, id: EntityId, simulator: Option<PlayerId>) -> Option<Happening> {
        let happening = self.entities.get_mut(&id)?.hand_to(simulator)?;
        self.index(std::slice::from_ref(&happening));
        Some(happening)
    }

    /// A report from `player`'s game, in its sync numbered `sequence`: taken only from the
    /// entity's simulator, for its generation, and newer than the last one taken. A wreck stays
    /// one, and so does a death. Of a ped only the motion is taken as it is: its health and
    /// armour only when lower (not at all when invincible; a death takes the armour), and the
    /// server's flags stay. Of an
    /// object, its motion. A place that is none is never taken; one outside the bounds, and a
    /// vehicle's health that rose, as the owner's rules in `receipt` say (`super::bounds`).
    pub(crate) fn report_within(
        &mut self,
        (player, sequence): (PlayerId, u32),
        report: &Report,
        receipt: &Receipt,
    ) -> Reported {
        let Some(entity) = self.entities.get_mut(&report.id) else {
            return Reported::default();
        };
        if entity.simulator != Some(player)
            || entity.generation != report.generation
            || entity.reported.is_some_and(|last| !newer(sequence, last))
            || !entity.simulated()
            || !super::bounds::possible(&report.body)
        {
            return Reported::default();
        }
        entity.reported = Some(sequence);
        let syncs = self.syncs.tally(Some(player));
        entity.watch.heard(player, receipt.now, syncs);
        self.quiet.heard(player);
        // Its game took this generation up: what it reports from now on has every change in it.
        entity.take = Take::NONE;
        let mut reported = entity.judge_place(&report.body, receipt);
        if !reported.taken {
            return reported;
        }
        entity.reported_at(receipt.now, &report.body);
        let kept = entity.body;
        let mut body = report.body;
        match entity.kind {
            Kind::Vehicle => {
                body.flags |= kept.flags & status::DESTROYED;
                // A locked engine is off in what the server holds, whatever one game shows.
                let decided = entity.detail.vehicle_detail();
                if decided.engine_locked {
                    body.flags &= !status::ENGINE;
                }
                // A vehicle held in place is where the server has it, and an invincible one as
                // whole as it was, whatever one game says.
                if decided.frozen {
                    (body.position, body.rotation) = (kept.position, kept.rotation);
                    body.velocity = [0; 3];
                }
                if decided.invincible {
                    (body.engine, body.body) = (kept.engine, kept.body);
                    body.flags &= !status::DESTROYED | kept.flags;
                }
                reported.repair = entity.judge_repair(&mut body, receipt.rules.repair);
            }
            Kind::Ped => {
                reported.unseated = body.flags & ped::UNSEATED != 0;
                let invincible = entity
                    .ped()
                    .is_some_and(|p| p.flags & ped_flag::INVINCIBLE != 0);
                keep_ped(&mut body, &kept, invincible);
            }
            Kind::Object => {
                (body.engine, body.body, body.flags) = (kept.engine, kept.body, kept.flags);
            }
        }
        if entity.kind != Kind::Vehicle {
            // Doors and a driver's controls are a vehicle's: a ped's or an object's report has
            // none to relay.
            body.doors = 0;
            body.inputs = Default::default();
        }
        self.set_body(report.id, body);
        reported
    }

    /// [`Registry::report_within`] with no rules of the owner's: whether it was taken.
    #[cfg(test)]
    pub(crate) fn report(&mut self, player: PlayerId, sequence: u32, report: &Report) -> bool {
        let rules = ReportRules {
            place: crate::world::checks::Check::Off,
            repair: crate::world::checks::Check::Off,
        };
        let receipt = Receipt {
            now: std::time::Instant::now(),
            player: None,
            rules,
        };
        self.report_within((player, sequence), report, &receipt)
            .taken
    }

    /// Whether `id` is a wreck or a dead ped.
    pub(crate) fn destroyed(&self, id: EntityId) -> bool {
        self.entities
            .get(&id)
            .is_some_and(|entity| entity.body.flags & status::DESTROYED != 0)
    }

    /// Its simulating game says `id` exploded: a wreck, as that game has it. No new generation,
    /// so the game is not made to take up the server's state. Whether it was not one before.
    pub(crate) fn wreck_reported(&mut self, id: EntityId) -> Result<bool, Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        let mut body = entity.body;
        let was = body.flags & status::DESTROYED != 0;
        body.flags = (body.flags | status::DESTROYED) & !status::ENGINE;
        body.engine = WRECKED_ENGINE;
        body.body = 0;
        self.set_body(id, body);
        Ok(!was)
    }

    /// Who should simulate each entity now (see the module's rules). `nearby` places the
    /// players in the world; `limits` are the streets' (what one game may simulate of them).
    pub(super) fn choose(
        &self,
        nearby: &Nearby,
        limits: Limits,
    ) -> BTreeMap<EntityId, Option<PlayerId>> {
        let mut choice = Choice::new(self, nearby, limits);
        // Vehicles a player drives, then vehicles a ped drives (with their driver), then the
        // other vehicles; then peds, a seated one with its vehicle; then objects.
        choice.driven_vehicles();
        choice.other_vehicles();
        choice.peds_and_objects();
        choice.chosen
    }
}

/// One round of [`Registry::choose`]: who simulates what, decided entity by entity.
struct Choice<'a> {
    registry: &'a Registry,
    nearby: &'a Nearby,
    /// The streets' limits: what one game may simulate of them.
    limits: Limits,
    /// What each game simulates, kept up to date as this round decides.
    loads: BTreeMap<PlayerId, Load>,
    /// The streets' own handed over this round to spread them ([`SPREAD_PER_ROUND`] at most).
    spread_moves: usize,
    /// Who simulates each entity, as decided so far.
    chosen: BTreeMap<EntityId, Option<PlayerId>>,
}

impl<'a> Choice<'a> {
    fn new(registry: &'a Registry, nearby: &'a Nearby, limits: Limits) -> Self {
        let loads = registry
            .simulating
            .iter()
            .map(|(player, ids)| {
                let mut load = Load::default();
                for entity in ids.iter().filter_map(|id| registry.entities.get(id)) {
                    load.add(entity, 1);
                }
                (*player, load)
            })
            .collect();
        Self {
            registry,
            nearby,
            limits,
            loads,
            spread_moves: 0,
            chosen: BTreeMap::new(),
        }
    }

    /// Vehicles a player drives, and vehicles a ped drives (with their driver). What belongs to a
    /// running street event stays with its host, whose script moves it, here and below: only a
    /// player at the wheel takes a car from it.
    fn driven_vehicles(&mut self) {
        let registry = self.registry;
        for entity in registry
            .entities
            .values()
            .filter(|e| e.kind == Kind::Vehicle)
        {
            if !entity.simulated() {
                self.decide(entity, None);
            } else if let Some(driver) = entity.player_driver() {
                self.decide(entity, Some(driver));
            } else if let Some(ped) = entity
                .driver()
                .and_then(|driver| EntityId::new(driver.get()))
                .and_then(|id| registry.entities.get(&id))
            {
                let simulator = if let Some(host) = ped.event_host().or(entity.event_host()) {
                    Some(host)
                } else if ped.ambient() {
                    self.spread(ped, PED_KEEP, &[Lane::Walking, Lane::Driving])
                } else {
                    self.rule(ped, PED_KEEP)
                };
                self.decide(ped, simulator);
                self.decide(entity, simulator);
            }
        }
    }

    /// The other vehicles.
    fn other_vehicles(&mut self) {
        let registry = self.registry;
        for entity in registry
            .entities
            .values()
            .filter(|e| e.kind == Kind::Vehicle)
        {
            if self.chosen.contains_key(&entity.id) {
                continue;
            }
            let simulator = if let Some(host) = entity.event_host() {
                Some(host)
            } else if let Some(lane) = entity.lane().filter(|_| entity.ambient()) {
                self.spread(entity, HANDOVER_DISTANCE, &[lane])
            } else {
                self.rule(entity, HANDOVER_DISTANCE)
            };
            self.decide(entity, simulator);
        }
    }

    /// Peds, a seated one with its vehicle; then objects.
    fn peds_and_objects(&mut self) {
        let registry = self.registry;
        for entity in registry.entities.values() {
            if self.chosen.contains_key(&entity.id) {
                continue;
            }
            let simulator = match entity.kind {
                Kind::Vehicle => continue,
                Kind::Ped => match registry.occupants.get(&holder(entity.id)) {
                    Some(seat) => self.chosen.get(&seat.entity).copied().flatten(),
                    None if entity.event_host().is_some() => entity.event_host(),
                    None if entity.ambient() => self.spread(entity, PED_KEEP, &[Lane::Walking]),
                    None => self.rule(entity, PED_KEEP),
                },
                Kind::Object if entity.event_host().is_some() => entity.event_host(),
                Kind::Object if entity.simulated() => self.rule(entity, HANDOVER_DISTANCE),
                Kind::Object => None,
            };
            self.decide(entity, simulator);
        }
    }

    /// `entity` goes to `to`: the loads follow.
    fn decide(&mut self, entity: &Entity, to: Option<PlayerId>) {
        if entity.simulator != to {
            if let Some(from) = entity.simulator {
                self.loads.entry(from).or_default().add(entity, -1);
            }
            if let Some(to) = to {
                self.loads.entry(to).or_default().add(entity, 1);
            }
        }
        self.chosen.insert(entity.id, to);
    }

    /// How far player `id` is from `entity`, if they are in the world and its bucket.
    fn distance_of(&self, id: PlayerId, entity: &Entity) -> Option<f32> {
        self.nearby.distance(id, entity.bucket, entity.position())
    }

    /// The players of `entity`'s bucket within `radius` of it, with how far each is: not those
    /// whose game lost it lately (`Registry::lost`), was silent about it ([`super::silence`]) or is
    /// never shown it.
    fn near(&self, entity: &Entity, radius: f32) -> Vec<(PlayerId, f32)> {
        let mut near = self.nearby.within(entity.bucket, entity.position(), radius);
        near.retain(|(id, _)| {
            !entity.lost_by(*id)
                && !self.registry.withheld_from(entity.id, *id)
                && !self
                    .registry
                    .maintained
                    .is_some_and(|now| entity.watch.passes_over(*id, now))
        });
        // One that was silent and has not spoken since only where there is no other.
        if let Some(now) = self.registry.maintained {
            let speaks = |id: PlayerId| self.registry.quiet.may_have(id, self.load(id).all, now);
            if near.iter().any(|(id, _)| speaks(*id)) {
                near.retain(|(id, _)| speaks(*id));
            }
        }
        near
    }

    /// `entity`'s simulator while it may keep it: within `keep`, and shown it.
    fn keeper(&self, entity: &Entity, keep: f32) -> Option<PlayerId> {
        entity.simulator.filter(|current| {
            self.distance_of(*current, entity)
                .is_some_and(|d| d <= keep)
                && !self.registry.withheld_from(entity.id, *current)
        })
    }

    /// `entity`'s simulator while it stays the one to have it: within `keep`, or farther (up to
    /// SIMULATE_RADIUS) until another, one of `near`, is within `keep` and nearer by [`NEARER_BY`], and may
    /// take it (`takes`). Chosen anew each round, one far from every game went back and forth between
    /// them, ten times a second.
    fn stays(
        &self,
        entity: &Entity,
        keep: f32,
        near: &[(PlayerId, f32)],
        takes: impl Fn(PlayerId) -> bool,
    ) -> Option<PlayerId> {
        self.keeper(entity, keep).or_else(|| {
            // Asked of the holder itself, not of `near`: that leaves out a game that has yet to say its first
            // word, and two such games would take it from each other each round and never come to speak.
            let holder = self.keeper(entity, SIMULATE_RADIUS)?;
            let away = self.distance_of(holder, entity)?;
            let nearer = |(id, distance): &(PlayerId, f32)| {
                *id != holder && *distance <= keep && distance + NEARER_BY <= away && takes(*id)
            };
            (!near.iter().any(nearer)).then_some(holder)
        })
    }

    /// Any entity but the streets' own: its simulator keeps it while within `keep`, or while none is
    /// clearly nearer ([`Choice::stays`]); then the nearest player within SIMULATE_RADIUS takes it.
    fn rule(&self, entity: &Entity, keep: f32) -> Option<PlayerId> {
        self.keeper(entity, keep).or_else(|| {
            let near = self.near(entity, SIMULATE_RADIUS);
            self.stays(entity, keep, &near, |_| true).or_else(|| {
                near.iter()
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(id, _)| *id)
            })
        })
    }

    /// The streets' own (with what goes with them, `unit`): kept as any entity, but handed to a
    /// nearby game that simulates SPREAD_MARGIN fewer, within its limits, so that a crowd's
    /// streets are spread over its games instead of all in the one that populates them. One
    /// whose simulator is gone or too far goes to the least-loaded game within `keep`, or else near
    /// it (the cell's populator when as loaded, then the nearest).
    fn spread(&mut self, entity: &Entity, keep: f32, unit: &[Lane]) -> Option<PlayerId> {
        let populator = self.registry.streets.populator(entity.bucket, entity.cell);
        let candidates = self.near(entity, SIMULATE_RADIUS);
        match self.stays(entity, keep, &candidates, |id| self.room(id, unit)) {
            Some(current) => {
                // One a game is near enough to keep is spread only to others as near: the farther one would
                // lose it to the nearer at once, and get it back the next round. One far from its game is not
                // spread to a game that would lose it a few steps on.
                let reach = match self.keeper(entity, keep) {
                    Some(_) => keep,
                    None => SIMULATE_RADIUS - NEARER_BY,
                };
                let others = within(&candidates, reach);
                if self.spread_moves < SPREAD_PER_ROUND
                    && let Some(other) = self.lightest(&others, populator, unit, Some(current))
                    && self.load(other).all + SPREAD_MARGIN <= self.load(current).all
                {
                    self.spread_moves += 1;
                    Some(other)
                } else {
                    Some(current)
                }
            }
            // Every game near is at its limit: the nearest, as before the limits.
            None => self
                .lightest(&within(&candidates, keep), populator, unit, None)
                .or_else(|| self.lightest(&candidates, populator, unit, None))
                .or_else(|| {
                    candidates
                        .iter()
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| *id)
                }),
        }
    }

    /// The least-loaded of `candidates` but `except` with room for `unit`: the cell's
    /// `populator` when as loaded, then the nearest.
    fn lightest(
        &self,
        candidates: &[(PlayerId, f32)],
        populator: Option<PlayerId>,
        unit: &[Lane],
        except: Option<PlayerId>,
    ) -> Option<PlayerId> {
        candidates
            .iter()
            .filter(|(id, _)| Some(*id) != except && self.room(*id, unit))
            .min_by(|a, b| {
                self.load(a.0)
                    .all
                    .cmp(&self.load(b.0).all)
                    .then((Some(a.0) != populator).cmp(&(Some(b.0) != populator)))
                    .then(a.1.total_cmp(&b.1))
            })
            .map(|(id, _)| *id)
    }

    /// What `id`'s game simulates, as this round counts it.
    fn load(&self, id: PlayerId) -> Load {
        self.loads.get(&id).copied().unwrap_or_default()
    }

    /// Whether `id`'s game may take `unit` under the streets' limits.
    fn room(&self, id: PlayerId, unit: &[Lane]) -> bool {
        let load = self.load(id);
        !self.limits.on()
            || unit
                .iter()
                .all(|lane| load.of(*lane) < self.limits.of(*lane).1)
    }
}

/// Those of `candidates` within `distance`.
fn within(candidates: &[(PlayerId, f32)], distance: f32) -> Vec<(PlayerId, f32)> {
    let mut within = candidates.to_vec();
    within.retain(|(_, away)| *away <= distance);
    within
}

/// What a game's report `body` of a ped keeps of what the server had (`kept`): health and armour
/// only fall, not at all for a dead or an `invincible` one, and the server's flags stay but
/// whether it lies limp.
fn keep_ped(body: &mut PackedBody, kept: &PackedBody, invincible: bool) {
    if invincible || kept.flags & ped::DEAD != 0 {
        (body.engine, body.body) = (kept.engine, kept.body);
        body.flags = kept.flags & !ped::LIMP | body.flags & ped::LIMP;
        return;
    }
    body.engine = body.engine.clamp(0, kept.engine.max(0));
    body.body = body.body.min(kept.body);
    let died = body.flags & ped::DEAD != 0 || body.engine <= 0;
    let limp = body.flags & ped::LIMP;
    body.flags = kept.flags & !ped::LIMP | limp | if died { ped::DEAD } else { 0 };
    if died {
        // A death takes the armour, as a player's.
        (body.engine, body.body) = (0, 0);
    }
}
