// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry: every entity by id, made, changed, indexed and removed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{
    Body, Detail, ENTITY_BASE, EntityId, Kind, ObjectDetail, PackedBody, PedDetail, Role, Take, ped,
};

use super::*;

#[derive(Default)]
pub(crate) struct Registry {
    pub(super) entities: BTreeMap<EntityId, Entity>,
    pub(super) grid: HashMap<(i32, i32), BTreeSet<EntityId>>,
    pub(super) occupants: BTreeMap<PlayerId, Occupant>,
    /// The door system: each door's hash (the resource's choice) and its entity.
    pub(super) doors: BTreeMap<u32, EntityId>,
    /// What each player's game simulates.
    pub(super) simulating: BTreeMap<PlayerId, BTreeSet<EntityId>>,
    /// Who populates which cell of the streets, and what each game was told.
    pub(crate) streets: super::cells::Cells,
    /// Which routing bucket each player is in, and the open buckets' settings.
    pub(crate) routing: crate::world::routing::Routing,
    /// Which games an entity is never shown to: none of them simulates it, nor what goes with it.
    pub(super) withheld: BTreeMap<EntityId, BTreeSet<PlayerId>>,
    pub(super) issued: u32,
    /// How many entities were ever taken out: whether one went since a rule last looked.
    pub(super) removed: u64,
    pub(super) maintained: Option<Instant>,
    /// When the last round of upkeep was, whatever hurried the next.
    pub(super) last_round: Option<Instant>,
    /// The games that were silent and have not spoken since (`silence`).
    pub(super) quiet: super::silence::Quiet,
    /// How often things change hands (`super::hands`), and the last whole minute.
    pub(super) hands: super::hands::Hands,
    pub(crate) last_minute: super::hands::Minute,
    /// The syncs taken of each player's game (`silence`).
    pub(super) syncs: super::silence::Syncs,
    /// How many entities each player's game lost in the current minute (`lost`).
    pub(super) losses: super::lost::Losses,
}

/// Half the range of a wrapping counter: one at most this far ahead of another is newer.
const HALF_RANGE: u32 = 1 << 31;

/// Whether wrapping counter `a` is ahead of `b`.
pub(super) fn newer(a: u32, b: u32) -> bool {
    let distance = a.wrapping_sub(b);
    distance > 0 && distance < HALF_RANGE
}

impl Registry {
    pub(crate) fn len(&self) -> usize {
        self.entities.len()
    }

    /// How many entities were taken out so far.
    pub(crate) fn removed(&self) -> u64 {
        self.removed
    }

    pub(crate) fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(&id)
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }

    /// Bring an entity into the world, at rest, simulated by nobody until the next
    /// maintenance (or a driver) gives it a game; with the default detail of its kind.
    pub(crate) fn create(
        &mut self,
        kind: Kind,
        model: u64,
        body: &Body,
        origin: Origin,
    ) -> Result<EntityId, Refusal> {
        let detail = match kind {
            Kind::Vehicle => Detail::None,
            Kind::Ped => Detail::Ped(PedDetail::default()),
            Kind::Object => Detail::Object(ObjectDetail::new(Role::Prop, 0)),
        };
        self.create_with(kind, model, body, origin, detail)
    }

    /// [`Registry::create`] with its detail. A ped's health is at most its maximum; peds and
    /// objects a resource makes do not count against a player.
    pub(crate) fn create_with(
        &mut self,
        kind: Kind,
        model: u64,
        body: &Body,
        origin: Origin,
        detail: Detail,
    ) -> Result<EntityId, Refusal> {
        if model == 0 || !detail.fits(kind) {
            return Err(Refusal::State);
        }
        let body = packed_body(body, &detail)?;
        self.check_room(&origin)?;
        let door = self.free_door(&detail)?;
        let id = self.next_id()?;
        // A player's game brings it into their bucket; a resource makes it in bucket 0.
        let bucket = match &origin {
            Origin::Player(player)
            | Origin::Street(player)
            | Origin::Event { host: player, .. } => self.routing.bucket_of(*player),
            Origin::Resource(_) => 0,
        };
        let cell = cell(body.position());
        self.grid.entry(cell).or_default().insert(id);
        if let Some(hash) = door {
            self.doors.insert(hash, id);
        }
        self.entities.insert(
            id,
            Entity {
                id,
                kind,
                model,
                origin,
                bucket,
                simulator: None,
                generation: 1,
                take: Take::ALL,
                body,
                seats: BTreeMap::new(),
                locked: false,
                // Peds and objects stay until deleted or their resource stops (a guard far from
                // every player is still there when one comes); vehicles leave when abandoned.
                orphan: if kind != Kind::Vehicle {
                    Orphan::Keep
                } else {
                    Orphan::WhenAbandoned
                },
                orphan_chosen: false,
                detail,
                life: Life::default(),
                pickup: Pickup::default(),
                door_move: None,
                reported: None,
                idle_since: None,
                dead_since: None,
                cell,
                appearance: Default::default(),
                dirt_decided: None,
                tank: Default::default(),
                lost: Vec::new(),
                weapon_ammo: BTreeMap::new(),
                track: Default::default(),
                watch: Default::default(),
                fastened: false,
                admitted: None,
            },
        );
        Ok(id)
    }

    /// Room for one more entity, and for one more that `origin`'s player brought.
    fn check_room(&self, origin: &Origin) -> Result<(), Refusal> {
        if self.entities.len() >= MAX_ENTITIES {
            return Err(Refusal::Limit);
        }
        if let Origin::Player(player) = origin
            && self.brought_by(*player) >= MAX_PROPOSED
        {
            return Err(Refusal::Limit);
        }
        Ok(())
    }

    /// The door system's hash of a door being made, refused when no other door may have it. A
    /// door of the door system has a hash of its own, which no other door has.
    fn free_door(&self, detail: &Detail) -> Result<Option<u32>, Refusal> {
        let door = detail
            .object()
            .filter(|object| object.role == Role::Door)
            .map(|object| object.door);
        match door {
            Some(0) => Err(Refusal::State),
            Some(hash) if self.doors.contains_key(&hash) => Err(Refusal::Taken),
            _ => Ok(door),
        }
    }

    /// The id the next entity gets.
    fn next_id(&mut self) -> Result<EntityId, Refusal> {
        let number = ENTITY_BASE.checked_add(self.issued).ok_or(Refusal::Limit)?;
        let id = EntityId::new(u64::from(number)).ok_or(Refusal::Limit)?;
        self.issued += 1;
        Ok(id)
    }

    /// The door the door system has for `hash`.
    pub(crate) fn door(&self, hash: u32) -> Option<EntityId> {
        self.doors.get(&hash).copied()
    }

    /// The routing bucket a seat holder is in: a player's, or a ped's (by its entity id).
    pub(crate) fn bucket_of(&self, holder: PlayerId) -> u32 {
        match EntityId::new(holder.get()) {
            Some(ped) => self.entities.get(&ped).map_or(0, |e| e.bucket),
            None => self.routing.bucket_of(holder),
        }
    }

    /// Put entity `id` in routing bucket `bucket`: whoever sits in it, players and peds, gets
    /// out, a ped leaves its seat, and nobody simulates it until a game of the new bucket takes
    /// it (a new generation). What that made happen.
    pub(crate) fn move_entity(
        &mut self,
        id: EntityId,
        bucket: u32,
    ) -> Result<Vec<Happening>, Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        if entity.bucket == bucket {
            return Ok(Vec::new());
        }
        let seated: Vec<(i8, PlayerId)> = entity.seats.iter().map(|(s, p)| (*s, *p)).collect();
        let ped = entity.kind == Kind::Ped;
        let mut happenings = Vec::new();
        for (seat, holder) in seated {
            if self.leave(holder).is_some() {
                happenings.push(Happening::Left {
                    player: holder,
                    entity: id,
                    seat,
                });
            }
        }
        if ped && let Some((vehicle, seat)) = self.leave(holder(id)) {
            happenings.push(Happening::Left {
                player: holder(id),
                entity: vehicle,
                seat,
            });
        }
        let ambient = self.entities.get(&id).is_some_and(Entity::ambient);
        if let Some(handover) = self.hand(id, None)
            && !ambient
        {
            happenings.push(handover);
        }
        if let Some(entity) = self.entities.get_mut(&id) {
            entity.bucket = bucket;
            entity.idle_since = None;
        }
        Ok(happenings)
    }

    /// How many entities `player` brought in that are in the world.
    pub(crate) fn brought_by(&self, player: PlayerId) -> usize {
        self.entities
            .values()
            .filter(|entity| entity.owner() == Some(player))
            .count()
    }

    /// How many entities resource `name` made that are in the world, and how many are peds.
    pub(crate) fn made_by(&self, name: &str) -> (usize, usize) {
        self.entities
            .values()
            .filter(|entity| entity.resource() == Some(name))
            .fold((0, 0), |(all, peds), entity| {
                (all + 1, peds + usize::from(entity.kind == Kind::Ped))
            })
    }

    /// The entities resource `name` made.
    pub(crate) fn of_resource(&self, name: &str) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|entity| entity.resource() == Some(name))
            .map(|entity| entity.id)
            .collect()
    }

    /// Take an entity out of the world; who sat in it, and where. A ped in a seat gives it up.
    pub(crate) fn remove(&mut self, id: EntityId) -> Option<(Entity, Vec<(PlayerId, i8)>)> {
        if self.entities.get(&id)?.kind == Kind::Ped {
            self.leave(holder(id));
        }
        let entity = self.entities.remove(&id)?;
        self.removed += 1;
        self.unindex(id, entity.simulator);
        if let Some(object) = entity.object()
            && object.role == Role::Door
            && self.doors.get(&object.door) == Some(&id)
        {
            self.doors.remove(&object.door);
        }
        if let Some(cell) = self.grid.get_mut(&entity.cell) {
            cell.remove(&id);
            if cell.is_empty() {
                self.grid.remove(&entity.cell);
            }
        }
        let seated: Vec<(PlayerId, i8)> = entity
            .seats
            .iter()
            .map(|(seat, player)| (*player, *seat))
            .collect();
        for (player, _) in &seated {
            self.occupants.remove(player);
        }
        Some((entity, seated))
    }

    pub(super) fn set_body(&mut self, id: EntityId, body: PackedBody) {
        let Some(entity) = self.entities.get_mut(&id) else {
            return;
        };
        entity.body = body;
        let now = cell(body.position());
        if now != entity.cell {
            let before = std::mem::replace(&mut entity.cell, now);
            if let Some(cell) = self.grid.get_mut(&before) {
                cell.remove(&id);
                if cell.is_empty() {
                    self.grid.remove(&before);
                }
            }
            self.grid.entry(now).or_default().insert(id);
        }
    }

    /// Entity `id` is fastened to something (nobody simulates it from now on) or let go (the next
    /// round of [`Registry::maintain`] gives it a game).
    pub(crate) fn set_fastened(&mut self, id: EntityId, fastened: bool) -> Vec<Happening> {
        let Some(entity) = self.entities.get_mut(&id) else {
            return Vec::new();
        };
        entity.fastened = fastened;
        // What carries it moves it: no speed of its own is kept for later.
        entity.decided(Take::ALL);
        if fastened {
            self.hand(id, None).into_iter().collect()
        } else {
            Vec::new()
        }
    }

    /// Fastened entity `id` is at `position` with what carries it: no game is made to take it up.
    pub(crate) fn carry_to(&mut self, id: EntityId, position: [f32; 3]) {
        let carried = self
            .entities
            .get(&id)
            .and_then(|entity| entity.body.unpack().ok())
            .and_then(|body| {
                PackedBody::pack(&Body {
                    position,
                    velocity: [0.0; 3],
                    ..body
                })
                .ok()
            });
        if let Some(body) = carried {
            self.set_body(id, body);
        }
    }

    /// A resource changes an entity's state: the server's word over its simulator's. A new
    /// generation makes its game take up `take`, the parts `edit` changes, and only those (with
    /// what earlier changes it has not reported since): the rest of its simulation goes on, so a
    /// car changed at speed is not set back. The other games follow the body as always.
    pub(crate) fn change(
        &mut self,
        id: EntityId,
        take: Take,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        let mut body = entity.body.unpack().map_err(|_| Refusal::State)?;
        edit(&mut body);
        let packed = PackedBody::pack(&body).map_err(|_| Refusal::State)?;
        self.grant(id, &packed);
        self.set_body(id, packed);
        if let Some(entity) = self.entities.get_mut(&id) {
            entity.generation = entity.generation.wrapping_add(1).max(1);
            entity.take = entity.take.with(take);
            entity.reported = None;
            entity.track.restart();
            entity.decided(take);
        }
        Ok(())
    }

    /// Change what the server decided of a ped or an object. Its body and generation stay: its
    /// simulating game is not made to take its state up, and the views carry the change.
    pub(crate) fn set_detail(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut Detail),
    ) -> Result<(), Refusal> {
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        let kind = entity.kind;
        let mut detail = entity.detail.clone();
        edit(&mut detail);
        if !detail.fits(kind) {
            return Err(Refusal::State);
        }
        entity.detail = detail;
        Ok(())
    }

    /// Mutable access to an entity, for the decisions that keep their own rules
    /// (`crate::creatures`).
    pub(crate) fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.entities.get_mut(&id)
    }

    /// A body the server decided (a hit, a death), without a new generation: the simulating game
    /// is ordered separately and keeps its motion.
    pub(crate) fn decide_body(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        let mut body = entity.body.unpack().map_err(|_| Refusal::State)?;
        edit(&mut body);
        let packed = PackedBody::pack(&body).map_err(|_| Refusal::State)?;
        self.grant(id, &packed);
        self.set_body(id, packed);
        Ok(())
    }

    /// The server's word gives `id` the state `to`: a health it raises may be reported.
    fn grant(&mut self, id: EntityId, to: &PackedBody) {
        if let Some(entity) = self.entities.get_mut(&id) {
            let from = entity.body;
            entity.track.grant(&from, to);
        }
    }

    /// Add a position to a ped's history, at the server's clock `at`.
    pub(crate) fn remember(&mut self, id: EntityId, at: u32) {
        if let Some(entity) = self.entities.get_mut(&id)
            && entity.kind == Kind::Ped
        {
            let position = entity.body.position();
            entity.life.history.push(at, position);
        }
    }

    pub(crate) fn set_locked(&mut self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        self.entities.get_mut(&id).ok_or(Refusal::Unknown)?.locked = locked;
        Ok(())
    }

    /// Who may take a seat of `id` from now on; whoever sits in it stays. Nothing when it is gone.
    pub(crate) fn admit(&mut self, id: EntityId, admitted: Option<Arc<BTreeSet<String>>>) {
        if let Some(entity) = self.entities.get_mut(&id) {
            entity.admitted = admitted;
        }
    }

    /// A resource sets an entity's orphan mode (`SetEntityOrphanMode`).
    pub(crate) fn set_orphan(&mut self, id: EntityId, orphan: Orphan) -> Result<(), Refusal> {
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        entity.orphan = orphan;
        entity.orphan_chosen = true;
        Ok(())
    }

    /// Keep the index of who simulates what in step with the hand-overs among `happenings`.
    pub(super) fn index(&mut self, happenings: &[Happening]) {
        for happening in happenings {
            if let Happening::Simulator {
                entity, from, to, ..
            } = happening
            {
                self.unindex(*entity, *from);
                if let Some(to) = to {
                    self.simulating.entry(*to).or_default().insert(*entity);
                }
            }
        }
    }

    pub(super) fn unindex(&mut self, id: EntityId, simulator: Option<PlayerId>) {
        if let Some(player) = simulator
            && let Some(ids) = self.simulating.get_mut(&player)
        {
            ids.remove(&id);
            if ids.is_empty() {
                self.simulating.remove(&player);
            }
        }
    }
}

/// `body` packed, a ped's health and armour kept within what it may have.
fn packed_body(body: &Body, detail: &Detail) -> Result<PackedBody, Refusal> {
    let mut body = *body;
    if let Detail::Ped(ped) = detail {
        body.engine = body.engine.clamp(0.0, f32::from(ped.max_health));
        body.body = body.body.clamp(0.0, ped::MAX_HEALTH);
    }
    PackedBody::pack(&body).map_err(|_| Refusal::State)
}
