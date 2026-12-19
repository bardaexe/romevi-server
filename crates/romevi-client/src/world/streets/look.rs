// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One census's dealing with the game's population: what is this game's to propose, and what
//! to delete or sweep away.

use std::collections::BTreeSet;
use std::time::Instant;

use romevi_game::pools;
use romevi_session::entity::{Body, Kind, status};
use romevi_session::packet::{Ambient, MAX_STREET_PROPOSALS};
use romevi_session::{DRIVER, MAX_SEAT};
use serde_json::{Value, json};

use crate::game::local::{ROTATION_ORDER, Reading};
use crate::game::{Game, native};

use super::appearance::appearance;
use super::cover::{Clearing, Lane, hold};
use super::deletions::delete;
use super::ghosts::{GHOST_NEAR, GHOSTS_PER_LOOK, kept, moving};
use super::holding::around;
use super::state::{Proposed, Streets, cell_of, distance, guid, handle_value};
use super::tick::{Census, near_making};

/// What is proposed is this near the player (the server takes up to 150 m).
pub(super) const REACH: f32 = 140.0;

/// The health read for a ped the game says nothing of.
const DEFAULT_HEALTH: i64 = 200;

/// One census's dealing with the game's population.
pub(super) struct Look<'a> {
    pub(super) game: &'a Game<'a>,
    pub(super) streets: &'a mut Streets,
    pub(super) census: &'a Census<'a>,
    pub(super) known: &'a BTreeSet<u64>,
    /// Where the framework is making a stand-in or copy: nothing near is dealt with.
    pub(super) making: &'a [[f32; 3]],
    /// The ambient population two censuses in a row found.
    pub(super) agreed: &'a BTreeSet<u32>,
    pub(super) reading: &'a Reading,
    pub(super) now: Instant,
}

/// A car's occupant: its seat, its value and what the census found of it.
pub(super) struct Occupant {
    pub(super) seat: i8,
    pub(super) guid: u128,
    pub(super) found: pools::Found,
}

impl Look<'_> {
    /// Whether `found` is the game's ambient population and still to be dealt with.
    pub(super) fn untouched(&self, found: &pools::Found) -> bool {
        pools::ambient(found.population)
            && self.agreed.contains(&found.handle)
            && !self.known.contains(&found.address)
            && !near_making(found.position, self.making)
            && !self.streets.own.contains_key(&found.handle)
            && !self.streets.deleting.contains_key(&found.handle)
            && !self.streets.stuck.contains(&found.handle)
            && !self.streets.clearing.contains_key(&found.handle)
            && !self
                .streets
                .proposed
                .values()
                .any(|own| own.handle == found.handle)
            && !self
                .streets
                .accepted
                .iter()
                .any(|(_, own)| own.handle == found.handle)
    }

    /// The census's own, nearest first.
    pub(super) fn nearest(&self, census: &pools::Census) -> Vec<pools::Found> {
        let mut found: Vec<pools::Found> = census
            .found
            .iter()
            .filter(|found| self.untouched(found))
            .copied()
            .collect();
        let at = self.reading.position;
        found.sort_by(|a, b| distance(a.position, at).total_cmp(&distance(b.position, at)));
        found
    }

    /// The script value of `found`, and that it is no script's (`IS_ENTITY_A_MISSION_ENTITY`).
    pub(super) fn value(&self, found: &pools::Found, kind: u8) -> Option<u128> {
        // SAFETY: from the features' tick, inside the framework's script scope on the game's
        // main thread; `found` is live (this census found it).
        let value =
            unsafe { romevi_game::hooks::entity_value(self.game.image(), found.address, kind) }?;
        let entity = handle_value(value);
        let script = self.game.bool(
            native!("IS_ENTITY_A_MISSION_ENTITY"),
            std::slice::from_ref(&entity),
        ) || (kind == pools::PED
            && self
                .game
                .bool(native!("IS_PED_A_PLAYER"), std::slice::from_ref(&entity)));
        (!script).then_some(value)
    }

    /// Everyone in a car, by seat: `None` when someone in it is not the game's ambient
    /// population (the player, a copy, a script's), and the car is left alone.
    pub(super) fn occupants(&self, car: u128) -> Option<Vec<Occupant>> {
        let vehicle = handle_value(car);
        let passengers = self
            .game
            .int(
                native!("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS"),
                std::slice::from_ref(&vehicle),
            )
            .unwrap_or(0)
            .clamp(0, i64::from(MAX_SEAT));
        let mut occupants = Vec::new();
        for seat in DRIVER..passengers as i8 {
            let Some(ped) = self
                .game
                .entity(
                    native!("GET_PED_IN_VEHICLE_SEAT"),
                    &[vehicle.clone(), json!(seat)],
                )
                .as_ref()
                .and_then(guid)
            else {
                continue;
            };
            // SAFETY: as in `value`.
            let address = unsafe { romevi_game::hooks::entity_address(self.game.image(), ped) }?;
            let found = *self.census.peds.at(address)?;
            if !pools::ambient(found.population)
                || self.known.contains(&address)
                || self
                    .game
                    .bool(native!("IS_ENTITY_A_MISSION_ENTITY"), &[handle_value(ped)])
                || self
                    .game
                    .bool(native!("IS_PED_A_PLAYER"), &[handle_value(ped)])
            {
                return None;
            }
            occupants.push(Occupant {
                seat,
                guid: ped,
                found,
            });
        }
        Some(occupants)
    }

    /// Leave one alone for a while: it cannot be proposed.
    pub(super) fn keep(&mut self, handle: u32) {
        self.streets.own.insert(handle, self.now);
    }

    /// Propose what is in this game's cells and near; what is in another's waits for a copy
    /// to stand for it (`super::cover`), and cars that drive themselves go.
    pub(super) fn discover(&mut self) -> Vec<Ambient> {
        let mut proposals = Vec::new();
        self.discover_vehicles(&mut proposals);
        self.discover_peds(&mut proposals);
        self.delete_ghosts();
        proposals
    }

    /// Cars that drive themselves deleted: at most [`GHOSTS_PER_LOOK`], each only when nothing
    /// holds on to it now (`super::holding`); one kept is logged and starts again, the rest stay
    /// due for the next look.
    fn delete_ghosts(&mut self) {
        let mut deleted = 0;
        for (handle, value) in self.streets.ghosts.ghosts(self.now) {
            if deleted >= GHOSTS_PER_LOOK {
                return;
            }
            self.streets.ghosts.calm(handle);
            let Some(found) = self.census.vehicles.by_handle(handle) else {
                continue;
            };
            let around = around(
                self.game,
                self.census,
                (found, value),
                self.reading.position,
            );
            if let Some(why) = kept(&around) {
                tracing::info!(
                    "streets: a car of the game's traffic moved with nobody in it near the player; kept: {}",
                    why.reason()
                );
                continue;
            }
            tracing::info!(
                "streets: a car of the game's traffic moved with nobody in it near the player; deleted"
            );
            delete(self.game, self.streets, handle, value, self.now);
            deleted += 1;
        }
    }

    /// Whether car `found` (value `value`), with nobody in it, moves: never proposed nor held,
    /// and watched while near the player (`super::ghosts`).
    fn empty_and_moving(&mut self, found: &pools::Found, value: u128) -> bool {
        let speed = self
            .game
            .float(
                native!("GET_ENTITY_SPEED"),
                std::slice::from_ref(&handle_value(value)),
            )
            .unwrap_or(f32::NAN);
        if !moving(speed) {
            return false;
        }
        if distance(found.position, self.reading.position) <= GHOST_NEAR {
            self.streets
                .ghosts
                .empty_and_moving(found.handle, value, self.now);
        } else {
            self.streets.ghosts.calm(found.handle);
        }
        true
    }

    /// A car in another game's cell, with its people: it waits for a copy of its lane to stand
    /// for it.
    fn hold_car(&mut self, car: &pools::Found, value: u128, occupants: &[Occupant]) {
        let entity = handle_value(value);
        let parked = crate::world::vehicles::state(self.game, &entity, 0).is_some_and(|state| {
            crate::world::vehicles::parked(self.game, &entity, state.flags, state.velocity)
        });
        let clearing = Clearing {
            guid: value,
            lane: if parked { Lane::Parked } else { Lane::Driving },
            since: self.now,
            riders: occupants.iter().map(|o| (o.found.handle, o.guid)).collect(),
            refused: false,
        };
        hold(self.streets, car.handle, clearing);
    }

    /// The cars nearest first, each with its people: proposed when in this game's cells and
    /// near, held for a copy when in another's.
    fn discover_vehicles(&mut self, proposals: &mut Vec<Ambient>) {
        for car in self.nearest(self.census.vehicles) {
            if proposals.len() >= MAX_STREET_PROPOSALS {
                return;
            }
            let mine = self
                .streets
                .cells
                .contains(&cell_of(car.position, self.streets.size));
            if mine && distance(car.position, self.reading.position) > REACH {
                continue;
            }
            let Some(value) = self.value(&car, pools::VEHICLE) else {
                self.keep(car.handle);
                continue;
            };
            let Some(occupants) = self.occupants(value) else {
                self.keep(car.handle);
                continue;
            };
            // Traffic that has not got its driver yet is never shared.
            if occupants.is_empty() && self.empty_and_moving(&car, value) {
                continue;
            }
            self.streets.ghosts.calm(car.handle);
            if !mine {
                // Another game populates it: its copies will stand for this.
                self.hold_car(&car, value, &occupants);
                continue;
            }
            if proposals.len() + 1 + occupants.len() > MAX_STREET_PROPOSALS {
                continue;
            }
            let Some(reference) = self.propose(proposals, Kind::Vehicle, &car, value, None) else {
                self.keep(car.handle);
                continue;
            };
            for occupant in &occupants {
                self.propose(
                    proposals,
                    Kind::Ped,
                    &occupant.found,
                    occupant.guid,
                    Some((reference, occupant.seat)),
                );
            }
        }
    }

    /// The pedestrians nearest first: proposed when in this game's cells and near, held for a
    /// copy when in another's; one in a car comes with the car.
    fn discover_peds(&mut self, proposals: &mut Vec<Ambient>) {
        for ped in self.nearest(self.census.peds) {
            if proposals.len() >= MAX_STREET_PROPOSALS {
                return;
            }
            let mine = self
                .streets
                .cells
                .contains(&cell_of(ped.position, self.streets.size));
            if mine && distance(ped.position, self.reading.position) > REACH {
                continue;
            }
            let Some(value) = self.value(&ped, pools::PED) else {
                self.keep(ped.handle);
                continue;
            };
            // A pedestrian in a car comes with the car, or not at all.
            if self.game.bool(
                native!("IS_PED_IN_ANY_VEHICLE"),
                &[
                    handle_value(value),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            ) {
                self.keep(ped.handle);
                continue;
            }
            if !mine {
                let clearing = Clearing {
                    guid: value,
                    lane: Lane::Walking,
                    since: self.now,
                    riders: Vec::new(),
                    refused: false,
                };
                hold(self.streets, ped.handle, clearing);
                continue;
            }
            if self
                .propose(proposals, Kind::Ped, &ped, value, None)
                .is_none()
            {
                self.keep(ped.handle);
            }
        }
    }

    /// Propose one: its reference, or none when its state cannot be read.
    pub(super) fn propose(
        &mut self,
        proposals: &mut Vec<Ambient>,
        kind: Kind,
        found: &pools::Found,
        value: u128,
        seat: Option<(u32, i8)>,
    ) -> Option<u32> {
        let game = self.game;
        let entity = handle_value(value);
        let one = std::slice::from_ref(&entity);
        let model = game.int(native!("GET_ENTITY_MODEL"), one).unwrap_or(0) as u64;
        if model == 0 {
            return None;
        }
        let Body {
            position,
            rotation,
            velocity,
            engine,
            body,
            flags,
            ..
        } = proposed_state(game, kind, &entity)?;
        let appearance = appearance(game, kind, &entity);
        let streets = &mut *self.streets;
        streets.references = streets.references.wrapping_add(1).max(1);
        let reference = streets.references;
        proposals.push(Ambient {
            reference,
            kind: kind.code(),
            model,
            position,
            rotation,
            velocity,
            engine,
            body,
            flags,
            seat,
            appearance,
        });
        streets.proposed.insert(
            reference,
            Proposed {
                guid: value,
                handle: found.handle,
                kind,
                model,
                since: self.now,
                parked: kind == Kind::Vehicle && flags & status::PARKED != 0,
                car: seat.map(|(car, _)| car),
            },
        );
        Some(reference)
    }

    /// A routing bucket without population: what the game's own population made goes, and
    /// only that. A car goes with its people, and not at all when someone in it is not the
    /// population's.
    pub(super) fn sweep(&mut self) {
        for car in self.nearest(self.census.vehicles) {
            let Some(value) = self.value(&car, pools::VEHICLE) else {
                self.keep(car.handle);
                continue;
            };
            let Some(occupants) = self.occupants(value) else {
                self.keep(car.handle);
                continue;
            };
            for occupant in &occupants {
                delete(
                    self.game,
                    self.streets,
                    occupant.found.handle,
                    occupant.guid,
                    self.now,
                );
            }
            delete(self.game, self.streets, car.handle, value, self.now);
        }
        for ped in self.nearest(self.census.peds) {
            if self.streets.deleting.contains_key(&ped.handle) {
                continue;
            }
            let Some(value) = self.value(&ped, pools::PED) else {
                self.keep(ped.handle);
                continue;
            };
            // One in a car goes with it.
            if self.game.bool(
                native!("IS_PED_IN_ANY_VEHICLE"),
                &[
                    handle_value(value),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            ) {
                self.keep(ped.handle);
                continue;
            }
            delete(self.game, self.streets, ped.handle, value, self.now);
        }
    }
}

/// The state a proposal carries: a vehicle's own (parked when it is), a ped's place and health.
fn proposed_state(game: &Game, kind: Kind, entity: &Value) -> Option<Body> {
    let one = std::slice::from_ref(entity);
    match kind {
        Kind::Vehicle => {
            let mut state = crate::world::vehicles::state(game, entity, 0)?;
            if crate::world::vehicles::parked(game, entity, state.flags, state.velocity) {
                state.flags |= status::PARKED;
            }
            Some(state)
        }
        _ => Some(Body {
            position: game.vector(native!("GET_ENTITY_COORDS"), &[entity.clone(), json!(true)])?,
            rotation: game
                .vector(
                    native!("GET_ENTITY_ROTATION"),
                    &[entity.clone(), json!(ROTATION_ORDER)],
                )
                .unwrap_or_default(),
            velocity: game
                .vector(
                    native!("GET_ENTITY_SPEED_VECTOR"),
                    &[entity.clone(), json!(false)],
                )
                .unwrap_or_default(),
            engine: game
                .int(native!("GET_ENTITY_HEALTH"), one)
                .unwrap_or(DEFAULT_HEALTH) as f32,
            body: 0.0,
            flags: 0,
            doors: 0,
            inputs: Default::default(),
        }),
    }
}
