// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which game simulates each entity, and what their reports may change.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use romevi_session::PlayerId;
use romevi_session::entity::{EntityId, Kind, Report, ped, ped_flag, status};

use super::*;

/// What one game simulates, as a round of [`Registry::maintain`] counts it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Load {
    pub(super) all: usize,
    pub(super) peds: usize,
    pub(super) vehicles: usize,
}

impl Load {
    /// Count `entity` in (`by` 1) or out (`by` -1).
    pub(super) fn add(&mut self, entity: &Entity, by: isize) {
        let step = |n: &mut usize| *n = n.saturating_add_signed(by);
        step(&mut self.all);
        if entity.ambient() {
            match entity.kind {
                Kind::Ped => step(&mut self.peds),
                Kind::Vehicle => step(&mut self.vehicles),
                Kind::Object => {}
            }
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

    /// Give `id` to `simulator` now (a new generation), as the registry does on its own.
    pub(crate) fn hand(&mut self, id: EntityId, simulator: Option<PlayerId>) -> Option<Happening> {
        let happening = self.entities.get_mut(&id)?.hand_to(simulator)?;
        self.index(std::slice::from_ref(&happening));
        Some(happening)
    }

    /// A report from `player`'s game, in its sync numbered `sequence`: taken only from the
    /// entity's simulator, for its generation, and newer than the last one taken. A wreck stays
    /// one, and so does a death. Of a ped only the motion is taken as it is: its health and
    /// armour only when lower (not at all when invincible), and the server's flags stay. Of an
    /// object, its motion.
    pub(crate) fn report(&mut self, player: PlayerId, sequence: u32, report: &Report) -> bool {
        let Some(entity) = self.entities.get_mut(&report.id) else {
            return false;
        };
        if entity.simulator != Some(player)
            || entity.generation != report.generation
            || entity.reported.is_some_and(|last| !newer(sequence, last))
            || !entity.simulated()
        {
            return false;
        }
        entity.reported = Some(sequence);
        let kept = entity.body;
        let mut body = report.body;
        match entity.kind {
            Kind::Vehicle => body.flags |= kept.flags & status::DESTROYED,
            Kind::Ped => {
                let invincible = entity
                    .ped()
                    .is_some_and(|p| p.flags & ped_flag::INVINCIBLE != 0);
                if invincible || kept.flags & ped::DEAD != 0 {
                    (body.engine, body.body) = (kept.engine, kept.body);
                    body.flags = kept.flags;
                } else {
                    body.engine = body.engine.clamp(0, kept.engine.max(0));
                    body.body = body.body.min(kept.body);
                    let died = body.flags & ped::DEAD != 0 || body.engine <= 0;
                    body.flags = kept.flags | if died { ped::DEAD } else { 0 };
                    if died {
                        body.engine = 0;
                    }
                }
            }
            Kind::Object => {
                (body.engine, body.body, body.flags) = (kept.engine, kept.body, kept.flags);
            }
        }
        self.set_body(report.id, body);
        true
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
        body.engine = -4000;
        body.body = 0;
        self.set_body(id, body);
        Ok(!was)
    }

    /// Who should simulate each entity now (see the module's rules). `nearby` places the
    /// players in the world; `limits` are the streets' (what one game may simulate of them).
    pub(super) fn choose(
        &self,
        nearby: &Nearby,
        limits: crate::world::entities::limits::Limits,
    ) -> BTreeMap<EntityId, Option<PlayerId>> {
        let distance_of =
            |id: PlayerId, entity: &Entity| nearby.distance(id, entity.bucket, entity.position());
        let near =
            |entity: &Entity, radius: f32| nearby.within(entity.bucket, entity.position(), radius);
        // What each game simulates, kept up to date as this round decides.
        let loads: RefCell<BTreeMap<PlayerId, Load>> = RefCell::new(
            self.simulating
                .iter()
                .map(|(player, ids)| {
                    let mut load = Load::default();
                    for entity in ids.iter().filter_map(|id| self.entities.get(id)) {
                        load.add(entity, 1);
                    }
                    (*player, load)
                })
                .collect(),
        );
        let spread_moves = Cell::new(0usize);
        let mut chosen = BTreeMap::new();
        let decide = |chosen: &mut BTreeMap<EntityId, Option<PlayerId>>,
                      entity: &Entity,
                      to: Option<PlayerId>| {
            if entity.simulator != to {
                let mut loads = loads.borrow_mut();
                if let Some(from) = entity.simulator {
                    loads.entry(from).or_default().add(entity, -1);
                }
                if let Some(to) = to {
                    loads.entry(to).or_default().add(entity, 1);
                }
            }
            chosen.insert(entity.id, to);
        };
        // Any entity but the streets' own: its simulator keeps it while within `keep`; then the
        // nearest player within SIMULATE_RADIUS takes it.
        let rule = |entity: &Entity, keep: f32| -> Option<PlayerId> {
            entity
                .simulator
                .filter(|current| distance_of(*current, entity).is_some_and(|d| d <= keep))
                .or_else(|| {
                    near(entity, SIMULATE_RADIUS)
                        .into_iter()
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| id)
                })
        };
        // The streets' own (with what goes with them, `unit`): kept as any entity, but handed to a
        // nearby game that simulates SPREAD_MARGIN fewer, within its limits, so that a crowd's
        // streets are spread over its games instead of all in the one that populates them. One
        // whose simulator is gone goes to the least-loaded game near it (the cell's populator
        // when as loaded, then the nearest).
        let spread = |entity: &Entity, keep: f32, unit: &[Kind]| -> Option<PlayerId> {
            let loads = loads.borrow();
            let load = |id: PlayerId| loads.get(&id).copied().unwrap_or_default();
            let room = |id: PlayerId| {
                let load = load(id);
                !limits.on()
                    || unit.iter().all(|kind| match kind {
                        Kind::Ped => load.peds < usize::from(limits.player_peds),
                        _ => load.vehicles < usize::from(limits.player_vehicles),
                    })
            };
            let populator = self.streets.populator(entity.bucket, entity.cell);
            let candidates = near(entity, SIMULATE_RADIUS);
            let lightest = |except: Option<PlayerId>| {
                candidates
                    .iter()
                    .filter(|(id, _)| Some(*id) != except && room(*id))
                    .min_by(|a, b| {
                        load(a.0)
                            .all
                            .cmp(&load(b.0).all)
                            .then((Some(a.0) != populator).cmp(&(Some(b.0) != populator)))
                            .then(a.1.total_cmp(&b.1))
                    })
                    .map(|(id, _)| *id)
            };
            match entity
                .simulator
                .filter(|current| distance_of(*current, entity).is_some_and(|d| d <= keep))
            {
                Some(current) => {
                    if spread_moves.get() < SPREAD_PER_ROUND
                        && let Some(other) = lightest(Some(current))
                        && load(other).all + SPREAD_MARGIN <= load(current).all
                    {
                        spread_moves.set(spread_moves.get() + 1);
                        Some(other)
                    } else {
                        Some(current)
                    }
                }
                // Every game near is at its limit: the nearest, as before the limits.
                None => lightest(None).or_else(|| {
                    candidates
                        .iter()
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| *id)
                }),
            }
        };
        // Vehicles a player drives, then vehicles a ped drives (with their driver), then the
        // other vehicles; then peds, a seated one with its vehicle; then objects.
        for entity in self.entities.values().filter(|e| e.kind == Kind::Vehicle) {
            if let Some(driver) = entity.player_driver() {
                decide(&mut chosen, entity, Some(driver));
            } else if let Some(ped) = entity
                .driver()
                .and_then(|driver| EntityId::new(driver.get()))
                .and_then(|id| self.entities.get(&id))
            {
                let simulator = if ped.ambient() {
                    spread(ped, PED_KEEP, &[Kind::Ped, Kind::Vehicle])
                } else {
                    rule(ped, PED_KEEP)
                };
                decide(&mut chosen, ped, simulator);
                decide(&mut chosen, entity, simulator);
            }
        }
        for entity in self.entities.values().filter(|e| e.kind == Kind::Vehicle) {
            if chosen.contains_key(&entity.id) {
                continue;
            }
            let simulator = if entity.ambient() {
                spread(entity, HANDOVER_DISTANCE, &[Kind::Vehicle])
            } else {
                rule(entity, HANDOVER_DISTANCE)
            };
            decide(&mut chosen, entity, simulator);
        }
        for entity in self.entities.values() {
            if chosen.contains_key(&entity.id) {
                continue;
            }
            let simulator = match entity.kind {
                Kind::Vehicle => continue,
                Kind::Ped => match self.occupants.get(&holder(entity.id)) {
                    Some(seat) => chosen.get(&seat.entity).copied().flatten(),
                    None if entity.ambient() => spread(entity, PED_KEEP, &[Kind::Ped]),
                    None => rule(entity, PED_KEEP),
                },
                Kind::Object if entity.simulated() => rule(entity, HANDOVER_DISTANCE),
                Kind::Object => None,
            };
            decide(&mut chosen, entity, simulator);
        }
        chosen
    }
}
