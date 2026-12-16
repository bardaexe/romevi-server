// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets (phase 5): pedestrians and traffic every player sees the same.
//!
//! The game makes its own population (its spawner, at the owner's `population_crowd` and
//! `population_traffic`); the server decides which game's population fills which part of the
//! map, so that two players standing together do not each bring a crowd of their own:
//!
//! - **Cells.** The map is cut into squares of [`CELL`] metres. Every cell within
//!   [`POPULATE_RADIUS`] of a player in the world has one populator: the nearest player when it
//!   was given, kept while within [`KEEP_RADIUS`] (so two players walking side by side do not
//!   trade cells at every step). A game is told its cells, and the limits, with
//!   `romevi:streets` `{on, empty, size, cells: [[x, y], ...], peds, vehicles}` whenever they
//!   change. `on` false: the streets are not shared (both cell limits 0, whatever a routing
//!   bucket says); each game keeps its own population, as before phase 5. `empty` true: the
//!   game's routing bucket has no population, so its game spawns none and removes what its own
//!   population had made (never what the server or a resource made).
//! - **Proposals.** A game proposes what its population made in its own cells
//!   (`street.propose`, at most [`MAX_STREET_PROPOSALS`] at once) and deletes what it made in
//!   cells others populate: there, it shows the others' copies. The server answers
//!   `romevi:street` `{accepted: [[reference, entity], ...], refused: [[reference, code],
//!   ...]}`, and an accepted one is an entity like any other ([`Origin::Street`]), simulated by
//!   the game that proposed it until the registry's rules hand it over: where games stand
//!   together, to the least loaded of them ([`entities::SPREAD_MARGIN`]), so that one game does
//!   not simulate a whole crowd's streets.
//! - **Acceptance.** A proposal is refused ([`Refusal`] codes) unless: the game's player is in
//!   the world and within [`REACH`] of it ([`Refusal::TooFar`]); the cell is the game's
//!   ([`Refusal::NotYours`]); its state is one ([`Refusal::State`]); no entity of its kind is
//!   within [`DUPLICATE`] metres ([`Refusal::Duplicate`]); and the cell, the game and the
//!   server are under their limits ([`Refusal::Limit`]): `street_cell_peds` and
//!   `street_cell_vehicles` a cell (12 and 8, scaled by `population_crowd` and
//!   `population_traffic`), `street_player_peds` and `street_player_vehicles` what one game
//!   simulates of them (48 and 32), and [`MAX_STREETS`] in all (half the world's entities, so
//!   resources keep room). A ped proposed in a vehicle of the same proposal sits in it, in any
//!   seat; it counts with the car, not against the pedestrians' limits (only the server's), and
//!   is refused as its car was when the car is. Parked and empty cars are proposed like any
//!   other; a parked one carries `status::PARKED`.
//! - **Cleanup.** The streets' own leave the world once no player in it has been within
//!   [`relevant`] for [`GRACE`], and a dead pedestrian or a wreck after
//!   `ped_dead_remove_seconds`, as any dead ped. Resources hear of them when a player deals
//!   with one (seats, deaths, wrecks), not of their coming and going.
//! - **Taken from the streets.** A player who takes the wheel of a street car pulls its driver
//!   out (the seat is the player's), and the car becomes theirs, as one they brought in
//!   ([`entities::MAX_PROPOSED`]).
//! - **Routing buckets** (`crate::buckets`). Each bucket has its own cells, populated by its own
//!   players, and its own street entities. A bucket whose population a resource turned off has
//!   none: its games are told it is empty, with no cells ([`Limits::CLOSED`]), so each removes
//!   its own population. A bucket in `strict` lockdown takes no proposal.
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use romevi_session::entity::{Body, Detail, EntityId, Kind, PedDetail, Task, status};
use romevi_session::packet::{Ambient, Appearance, MAX_APPEARANCES, MAX_STREET_PROPOSALS};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, Error, MAX_SEAT, PlayerId};
use serde_json::json;

use crate::entities::{self, CELL, Happening, Origin, Presence, Refusal, Registry};
use crate::referee::Decisions;
use crate::{Requester, Shared};

/// A player's game populates the cells within this (from the player to the cell's nearest
/// point).
pub(crate) const POPULATE_RADIUS: f32 = 160.0;
/// A populator keeps a cell while within this of it.
pub(crate) const KEEP_RADIUS: f32 = 240.0;
/// A game proposes what is within this of its player.
pub(crate) const REACH: f32 = entities::SIMULATE_RADIUS;
/// Another entity of the kind this near is the same one.
pub(crate) const DUPLICATE: f32 = 2.0;
/// The streets' own leave this long after nobody was near.
pub(crate) const GRACE: Duration = Duration::from_secs(5);
/// The most of the streets' own in the world.
pub(crate) const MAX_STREETS: usize = entities::MAX_ENTITIES / 2;
/// The limits when the owner sets none.
pub(crate) const DEFAULT_CELL_PEDS: u16 = 12;
pub(crate) const DEFAULT_CELL_VEHICLES: u16 = 8;
pub(crate) const DEFAULT_PLAYER_PEDS: u16 = 48;
pub(crate) const DEFAULT_PLAYER_VEHICLES: u16 = 32;

const STREETS: &str = "romevi:streets";
/// Put to the resources for each proposal (`Streets.OnProposed`, which may refuse it):
/// `{model, kind, position}`.
pub(crate) const STREET_ENTITY: &str = "romevi:streetEntity";
const ANSWER: &str = "romevi:street";
/// To a game: how the streets' own it asked about look.
const APPEARANCE: &str = "romevi:appearance";

/// Within this of a player, one of the streets' own is still needed: a little past where the
/// views stop showing it.
pub(crate) const fn relevant(kind: Kind) -> f32 {
    match kind {
        Kind::Ped => 250.0,
        Kind::Vehicle | Kind::Object => entities::RELEVANT_RADIUS,
    }
}

/// How full the streets may be: a cell, and what one game simulates. All zero: the streets
/// are not shared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Limits {
    pub cell_peds: u16,
    pub cell_vehicles: u16,
    pub player_peds: u16,
    pub player_vehicles: u16,
    /// A routing bucket without population: its streets are empty.
    pub closed: bool,
}

impl Limits {
    /// A routing bucket without population: nobody populates a cell, nothing is shared, and
    /// its games remove their own population.
    pub(crate) const CLOSED: Self = Self {
        cell_peds: 0,
        cell_vehicles: 0,
        player_peds: 0,
        player_vehicles: 0,
        closed: true,
    };

    /// Whether the streets are shared at all: the owner's cell limits, not a routing bucket's
    /// population (`street_cell_peds 0` and `street_cell_vehicles 0` turn sharing off whatever
    /// a resource does to a bucket).
    pub(crate) fn on(&self) -> bool {
        self.cell_peds > 0 || self.cell_vehicles > 0
    }

    /// Whether games populate cells of the streets.
    fn populates(&self) -> bool {
        !self.closed && self.on()
    }

    /// A cell's limit and a game's, for `kind`.
    fn of(&self, kind: Kind) -> (usize, usize) {
        match kind {
            Kind::Ped => (self.cell_peds.into(), self.player_peds.into()),
            _ => (self.cell_vehicles.into(), self.player_vehicles.into()),
        }
    }
}

/// Who populates which cell of which routing bucket, and what each game was told.
#[derive(Debug, Default)]
pub(crate) struct Cells {
    owners: BTreeMap<(u32, (i32, i32)), PlayerId>,
    told: BTreeMap<PlayerId, (Vec<(i32, i32)>, Limits)>,
}

/// How far `at` is from the nearest point of `cell`, on the ground.
fn reach(cell: (i32, i32), at: [f32; 3]) -> f32 {
    let axis = |index: i32, value: f32| {
        let low = index as f32 * CELL;
        (low - value).max(value - (low + CELL)).max(0.0)
    };
    axis(cell.0, at[0]).hypot(axis(cell.1, at[1]))
}

/// The cells within `radius` of `at`.
fn cells_within(at: [f32; 3], radius: f32) -> impl Iterator<Item = (i32, i32)> {
    let low = entities::cell_of([at[0] - radius, at[1] - radius, 0.0]);
    let high = entities::cell_of([at[0] + radius, at[1] + radius, 0.0]);
    (low.0..=high.0)
        .flat_map(move |x| (low.1..=high.1).map(move |y| (x, y)))
        .filter(move |cell| reach(*cell, at) <= radius)
}

impl Cells {
    /// Who populates `cell` of routing bucket `bucket`.
    pub(crate) fn populator(&self, bucket: u32, cell: (i32, i32)) -> Option<PlayerId> {
        self.owners.get(&(bucket, cell)).copied()
    }

    /// The cells `player` populates.
    #[cfg(test)]
    pub(crate) fn of(&self, player: PlayerId) -> Vec<(i32, i32)> {
        self.owners
            .iter()
            .filter(|(_, owner)| **owner == player)
            .map(|((_, cell), _)| *cell)
            .collect()
    }

    /// Give out the cells for where the players are now, each routing bucket's to its own
    /// players (`limits` in a bucket with population, [`Limits::CLOSED`] in one without): what
    /// each game must be told.
    pub(crate) fn assign(
        &mut self,
        players: &[Presence],
        routing: &crate::buckets::Routing,
        limits: Limits,
    ) -> Vec<Happening> {
        let limits_in = |bucket: u32| {
            if routing.populated(bucket) {
                limits
            } else {
                Limits::CLOSED
            }
        };
        let active: Vec<(PlayerId, u32, [f32; 3])> = players
            .iter()
            .filter(|p| p.active)
            .filter_map(|p| Some((p.id, routing.bucket_of(p.id), p.position?)))
            .collect();
        self.owners.retain(|(bucket, cell), owner| {
            limits_in(*bucket).populates()
                && active.iter().any(|(id, theirs, at)| {
                    id == owner && theirs == bucket && reach(*cell, *at) <= KEEP_RADIUS
                })
        });
        for (_, bucket, at) in &active {
            if !limits_in(*bucket).populates() {
                continue;
            }
            for cell in cells_within(*at, POPULATE_RADIUS) {
                if self.owners.contains_key(&(*bucket, cell)) {
                    continue;
                }
                // The nearest player of the bucket (the lower id when as near).
                if let Some((owner, _, _)) = active
                    .iter()
                    .filter(|(_, theirs, _)| theirs == bucket)
                    .min_by(|a, b| {
                        reach(cell, a.2)
                            .total_cmp(&reach(cell, b.2))
                            .then(a.0.cmp(&b.0))
                    })
                {
                    self.owners.insert((*bucket, cell), *owner);
                }
            }
        }
        let mut cells: BTreeMap<PlayerId, Vec<(i32, i32)>> = BTreeMap::new();
        for ((_, cell), owner) in &self.owners {
            cells.entry(*owner).or_default().push(*cell);
        }
        self.told
            .retain(|player, _| players.iter().any(|p| p.id == *player));
        let mut happenings = Vec::new();
        for presence in players {
            let limits = limits_in(routing.bucket_of(presence.id));
            let mine = cells.remove(&presence.id).unwrap_or_default();
            let known = self.told.get(&presence.id);
            if known.is_some_and(|(had, told)| *had == mine && *told == limits) {
                continue;
            }
            // A game is told nothing until it is in the world with the streets shared or its
            // bucket empty (its own population is its own until then).
            if known.is_none() && (!presence.active || (!limits.on() && !limits.closed)) {
                continue;
            }
            self.told.insert(presence.id, (mine.clone(), limits));
            happenings.push(Happening::Populate {
                player: presence.id,
                cells: mine,
                limits,
            });
        }
        happenings
    }
}

/// `romevi:streets` for a game.
pub(crate) fn populate_event(cells: &[(i32, i32)], limits: Limits) -> Option<Event> {
    Event::new(
        STREETS,
        vec![json!({
            "on": limits.on(),
            "empty": limits.closed,
            "size": CELL,
            "cells": cells.iter().map(|(x, y)| [*x, *y]).collect::<Vec<_>>(),
            "peds": limits.cell_peds,
            "vehicles": limits.cell_vehicles,
        })],
    )
    .ok()
}

/// What one proposal came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Accepted(u32, EntityId),
    Refused(u32, Refusal),
}

/// Settle `player`'s proposal (at `at`, `None` when out of the world) against the registry:
/// vehicles first, then peds (seated in a vehicle of the proposal when they name one). What
/// is accepted is handed to `player`'s game.
pub(crate) fn settle(
    registry: &mut Registry,
    player: PlayerId,
    at: Option<[f32; 3]>,
    proposals: &[Ambient],
    limits: Limits,
) -> Vec<Answer> {
    let mut answers = Vec::new();
    let mut accepted: BTreeMap<u32, EntityId> = BTreeMap::new();
    let mut refused: BTreeMap<u32, Refusal> = BTreeMap::new();
    let mut ordered: Vec<&Ambient> = proposals.iter().collect();
    ordered.sort_by_key(|p| p.kind != Kind::Vehicle.code());
    for proposal in ordered {
        // Someone in a car that was refused is refused as it was: it goes, or stays, with it.
        let theirs = proposal
            .seat
            .and_then(|(car, _)| refused.get(&car))
            .copied();
        let outcome = match theirs {
            Some(code) => Err(code),
            None => settle_one(registry, player, at, proposal, limits, &accepted),
        };
        let answer = match outcome {
            Ok(id) => {
                accepted.insert(proposal.reference, id);
                Answer::Accepted(proposal.reference, id)
            }
            Err(code) => {
                refused.insert(proposal.reference, code);
                Answer::Refused(proposal.reference, code)
            }
        };
        answers.push(answer);
    }
    answers
}

fn settle_one(
    registry: &mut Registry,
    player: PlayerId,
    at: Option<[f32; 3]>,
    proposal: &Ambient,
    limits: Limits,
    accepted: &BTreeMap<u32, EntityId>,
) -> Result<EntityId, Refusal> {
    let at = at.ok_or(Refusal::Absent)?;
    // The player's routing bucket: its cells, its entities; nothing in `strict` lockdown.
    let bucket = registry.routing.bucket_of(player);
    if !registry.routing.lockdown(bucket).streets() {
        return Err(Refusal::Resource);
    }
    let kind = Kind::from_code(proposal.kind)
        .filter(|kind| *kind != Kind::Object)
        .ok_or(Refusal::State)?;
    let body = Body {
        position: proposal.position,
        rotation: proposal.rotation,
        velocity: proposal.velocity,
        engine: proposal.engine,
        body: proposal.body,
        flags: proposal.flags,
    };
    if proposal.model == 0 || !body.valid() {
        return Err(Refusal::State);
    }
    if entities::distance(at, body.position) > REACH {
        return Err(Refusal::TooFar);
    }
    let cell = entities::cell_of(body.position);
    if registry.streets.populator(bucket, cell) != Some(player) {
        return Err(Refusal::NotYours);
    }
    let seat = match proposal.seat {
        Some((vehicle, seat)) if kind == Kind::Ped => {
            if !(DRIVER..=MAX_SEAT).contains(&seat) {
                return Err(Refusal::Seat);
            }
            Some((*accepted.get(&vehicle).ok_or(Refusal::Seat)?, seat))
        }
        Some(_) => return Err(Refusal::State),
        None => None,
    };
    // A ped in a car stands where the car is: only one on foot can be another's double.
    if seat.is_none()
        && registry.near(body.position, DUPLICATE).any(|other| {
            other.kind == kind
                && other.bucket == bucket
                && registry.seat_of(entities::holder(other.id)).is_none()
                && entities::distance(other.position(), body.position) <= DUPLICATE
        })
    {
        return Err(Refusal::Duplicate);
    }
    // Someone in a car is counted with the car: a cell's and a game's pedestrians are those
    // on foot. Everything counts against the server's limit.
    let (per_cell, per_player) = limits.of(kind);
    let on_foot = |e: &entities::Entity| {
        e.kind != Kind::Ped || registry.seat_of(entities::holder(e.id)).is_none()
    };
    let in_cell = registry
        .in_cell(cell)
        .filter(|e| e.ambient() && e.kind == kind && e.bucket == bucket && on_foot(e))
        .count();
    let simulated = registry
        .simulated_by(player)
        .into_iter()
        .filter_map(|id| registry.get(id))
        .filter(|e| e.ambient() && e.kind == kind && on_foot(e))
        .count();
    let all = registry.all().filter(|e| e.ambient()).count();
    let counted = seat.is_none() && (in_cell >= per_cell || simulated >= per_player);
    if counted || all >= MAX_STREETS {
        return Err(Refusal::Limit);
    }
    // A pedestrian walks about; a driver is left to drive (its simulating game has it drive
    // about, and nothing is ordered).
    let detail = match kind {
        Kind::Ped => Detail::Ped(PedDetail {
            task: if seat.is_some() {
                Task::Stand
            } else {
                Task::Wander
            },
            ..PedDetail::default()
        }),
        _ => Detail::None,
    };
    let id = registry.create_with(kind, proposal.model, &body, Origin::Street(player), detail)?;
    if let Some(entity) = registry.get_mut(id) {
        entity.appearance = appearance_of(kind, proposal.appearance);
    }
    registry.hand(id, Some(player));
    if let Some((vehicle, seat)) = seat
        && let Err(code) = registry.sit_ped(id, vehicle, seat)
    {
        registry.remove(id);
        return Err(code);
    }
    Ok(id)
}

/// What is kept of a proposal's appearance: what is one, and only what its kind has (an outfit
/// for a pedestrian, dirt for a car).
fn appearance_of(kind: Kind, proposed: Appearance) -> Appearance {
    let checked = proposed.checked();
    match kind {
        Kind::Ped => Appearance {
            dirt: None,
            ..checked
        },
        Kind::Vehicle => Appearance {
            outfit: 0,
            ..checked
        },
        Kind::Object => Appearance::default(),
    }
}

/// How the streets' own among `ids` look, for a game in routing bucket `bucket`: an entry for
/// each of them in that bucket, `[id, outfit, dirt]` (0 and null for what is not known).
fn appearances(registry: &Registry, bucket: u32, ids: &[u32]) -> Vec<serde_json::Value> {
    ids.iter()
        .filter_map(|id| {
            let id = EntityId::new(u64::from(*id))?;
            let entity = registry.get(id)?;
            (matches!(entity.origin, Origin::Street(_)) && entity.bucket == bucket)
                .then(|| json!([id.get(), entity.appearance.outfit, entity.appearance.dirt]))
        })
        .collect()
}

/// A game's proposals, while the resources are asked about them.
#[derive(Debug)]
pub(crate) struct Asked {
    pub player: PlayerId,
    pub connection: u64,
    pub proposals: Vec<Ambient>,
}

/// The references among `proposals` that go with `refused` ones: a car refused takes its
/// people with it, and a person refused in a car takes the car (and so its other people).
fn with_their_cars(proposals: &[Ambient], refused: &mut BTreeSet<u32>) {
    let cars: BTreeSet<u32> = proposals
        .iter()
        .filter_map(|p| p.seat.map(|(car, _)| (p.reference, car)))
        .filter(|(person, _)| refused.contains(person))
        .map(|(_, car)| car)
        .collect();
    refused.extend(cars);
    let people: Vec<u32> = proposals
        .iter()
        .filter(|p| p.seat.is_some_and(|(car, _)| refused.contains(&car)))
        .map(|p| p.reference)
        .collect();
    refused.extend(people);
}

impl Shared {
    /// `SetStreetModelAllowed(model, allowed)` from `resource`: a model it keeps out of the
    /// streets, or lets back. `None`: every model it refused (it stopped).
    pub(crate) fn set_street_model_allowed(
        &self,
        resource: &str,
        model: Option<u64>,
        allowed: bool,
    ) {
        let mut models = self.street_models.lock().unwrap_or_else(|e| e.into_inner());
        match (model, allowed) {
            (Some(model), false) => {
                models.entry(model).or_default().insert(resource.to_owned());
            }
            (Some(model), true) => {
                if let Some(refusers) = models.get_mut(&model) {
                    refusers.remove(resource);
                    if refusers.is_empty() {
                        models.remove(&model);
                    }
                }
            }
            (None, _) => models.retain(|_, refusers| {
                refusers.remove(resource);
                !refusers.is_empty()
            }),
        }
    }

    /// Whether a resource keeps `model` out of the streets.
    pub(crate) fn street_model_refused(&self, model: u64) -> bool {
        self.street_models
            .lock()
            .is_ok_and(|models| models.contains_key(&model))
    }

    /// `romevi:streetEntity` for each of `asked`'s proposals a resource has not refused by
    /// model already.
    pub(crate) fn street_events(&self, asked: &Asked) -> Vec<(u32, Event)> {
        asked
            .proposals
            .iter()
            .filter(|p| !self.street_model_refused(p.model))
            .filter_map(|p| {
                let kind = Kind::from_code(p.kind)?;
                let mut body = json!({
                    "model": p.model as i64,
                    "kind": kind.name(),
                    "position": p.position,
                });
                if kind == Kind::Vehicle {
                    body["parked"] = json!(p.flags & status::PARKED != 0);
                }
                if let Some((_, seat)) = p.seat {
                    body["seat"] = json!(seat);
                }
                let event = Event::new(STREET_ENTITY, vec![body]).ok()?;
                Some((p.reference, event))
            })
            .collect()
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
            player_peds: read("street_player_peds", DEFAULT_PLAYER_PEDS),
            player_vehicles: read("street_player_vehicles", DEFAULT_PLAYER_VEHICLES),
            closed: false,
        }
    }

    /// `street.propose` from `member`'s game: put to the resources (`romevi:streetEntity`, each
    /// one a hook may refuse), then settled and answered `romevi:street`.
    pub(crate) fn propose_street(
        &self,
        member: &Requester,
        proposals: &[Ambient],
    ) -> Result<(), Error> {
        if proposals.is_empty() || proposals.len() > MAX_STREET_PROPOSALS {
            return Err(Error::BadFrame);
        }
        let asked = Asked {
            player: member.id,
            connection: member.connection,
            proposals: proposals.to_vec(),
        };
        match self.resources.get() {
            Some(service) => {
                if let Err(asked) = service.street(asked) {
                    let busy = asked
                        .proposals
                        .iter()
                        .map(|p| Answer::Refused(p.reference, Refusal::Busy))
                        .collect();
                    self.answer_street(asked.player, busy);
                }
            }
            None => self.settle_street(asked, &BTreeSet::new()),
        }
        Ok(())
    }

    /// Settle `asked` once the resources answered: `cancelled` are the references a
    /// `romevi:streetEntity` handler cancelled. A model a resource refused with
    /// `SetStreetModelAllowed` is refused too, and a car goes with its people.
    pub(crate) fn settle_street(&self, asked: Asked, cancelled: &BTreeSet<u32>) {
        let limits = self.street_limits();
        let mut refused: BTreeSet<u32> = cancelled.clone();
        refused.extend(
            asked
                .proposals
                .iter()
                .filter(|p| self.street_model_refused(p.model))
                .map(|p| p.reference),
        );
        with_their_cars(&asked.proposals, &mut refused);
        let kept: Vec<Ambient> = asked
            .proposals
            .iter()
            .filter(|p| !refused.contains(&p.reference))
            .copied()
            .collect();
        let mut answers = Vec::new();
        if !kept.is_empty() {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let at = self
                .member_at(&lobby, asked.player, asked.connection)
                .ok()
                .flatten()
                .filter(|_| limits.on());
            answers = settle(&mut lobby.entities, asked.player, at, &kept, limits);
        }
        answers.extend(
            asked
                .proposals
                .iter()
                .filter(|p| refused.contains(&p.reference))
                .map(|p| Answer::Refused(p.reference, Refusal::Resource)),
        );
        self.answer_street(asked.player, answers);
    }

    /// `street.appearance` from `member`'s game: how the streets' own of its routing bucket
    /// among `ids` look, answered `romevi:appearance`.
    pub(crate) fn street_appearance(&self, member: &Requester, ids: &[u32]) -> Result<(), Error> {
        if ids.is_empty() || ids.len() > MAX_APPEARANCES {
            return Err(Error::BadFrame);
        }
        let looks = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let bucket = lobby.entities.bucket_of(member.id);
            appearances(&lobby.entities, bucket, ids)
        };
        let mut decisions = Decisions::default();
        if let Ok(event) = Event::new(APPEARANCE, vec![json!({ "looks": looks })]) {
            decisions.order([member.id], &event);
        }
        self.send(decisions);
        Ok(())
    }

    /// `romevi:street` to `player`'s game.
    fn answer_street(&self, player: PlayerId, answers: Vec<Answer>) {
        let (mut accepted, mut refused) = (Vec::new(), Vec::new());
        for answer in answers {
            match answer {
                Answer::Accepted(reference, id) => accepted.push(json!([reference, id.get()])),
                Answer::Refused(reference, code) => refused.push(json!([reference, code as u32])),
            }
        }
        let mut decisions = Decisions::default();
        if let Ok(event) = Event::new(
            ANSWER,
            vec![json!({"accepted": accepted, "refused": refused})],
        ) {
            decisions.order([player], &event);
        }
        self.send(decisions);
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod load;
