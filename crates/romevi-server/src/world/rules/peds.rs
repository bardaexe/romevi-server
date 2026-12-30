// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that resources create (`crate::world::peds` holds the relationship groups, the damage
//! rules and the events): hits taken on peds, creation within the resources' limits, tasks,
//! health and relationship groups.
use std::time::Instant;

use romevi_session::entity::{
    Body, Detail, EntityId, Kind, PedDetail, Take, Task, ped, ped_flag, take,
};
use romevi_session::order::{Damage, Order};
use romevi_session::{DRIVER, Error, PlayerId, resource::Event};
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Happening, Origin, Refusal, Removal, holder};
use crate::world::fights;
use crate::world::peds::{
    Blow, MAX_GROUP_NAME, MAX_GROUPS, MAX_RELATIONS, PED_DAMAGED, TASK_ENDED, created, died_event,
    revived, source,
};
use crate::world::roster::{Requester, Sight};
use crate::world::rules::told;

/// The most a relation between two groups is (hate); 255 is the game's "none".
pub(crate) const MAX_RELATION: u8 = 5;
/// The relation the game reads as none.
const NO_RELATION: u8 = 255;

/// How many entities, and of them peds, one resource may have in the world
/// (`resource_entity_limit`, `resource_ped_limit`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResourceLimits {
    pub(crate) entities: usize,
    pub(crate) peds: usize,
}

impl<L: Sight> World<L> {
    /// Whom an order about ped `id` goes to: its simulating game, `other`'s, and every game
    /// that has it in view.
    pub(crate) fn ped_watchers(&self, id: EntityId, other: PlayerId) -> Vec<PlayerId> {
        let mut watchers = vec![other];
        watchers.extend(self.entities.get(id).and_then(|entity| entity.simulator));
        watchers.extend(
            self.seats
                .iter()
                .filter(|(_, seat)| seat.link.in_range(id))
                .map(|(player, _)| *player),
        );
        watchers.sort();
        watchers.dedup();
        watchers
    }

    /// Lower ped `id`'s armour and health by a hit the referee took (the armour takes it first,
    /// as a player's: `fights::deal`), and order and tell it.
    pub(crate) fn hurt_ped(
        &mut self,
        id: EntityId,
        blow: Blow,
        now: Instant,
        decisions: &mut Decisions,
    ) {
        let Some(entity) = self.entities.get_mut(id) else {
            return;
        };
        let (health, max) = entity.health();
        let amount = blow.points / fights::FULL_HEALTH_POINTS * max;
        let dealt = fights::deal(amount, (health, entity.armour()), entity.dead());
        entity.life.last_hurt = Some((blow.attacker, blow.weapon, now));
        let _ = self.entities.decide_body(id, |body| {
            body.engine = dealt.health;
            body.body = dealt.armour;
            if dealt.killed {
                body.flags |= ped::DEAD;
            }
        });
        let watchers = self.ped_watchers(id, blow.claimant);
        let order = Order::Damage(Damage {
            target: u64::from(id.get()),
            attacker: blow.attacker,
            weapon: blow.weapon,
            damage: amount,
            health: dealt.health,
            dead: dealt.killed,
            bone: blow.bone,
            cause: None,
            armour: Some(dealt.armour),
        });
        decisions.order(watchers, &order);
        if let Ok(event) = Event::new(PED_DAMAGED, vec![ped_hit(id, &blow, amount, &dealt)]) {
            decisions.resources.push((source(blow.attacker), event));
        }
        if dealt.killed {
            decisions
                .resources
                .extend(died_event(id, Some(blow.attacker), blow.weapon, blow.bone));
        }
    }
}

/// The hit of `amount` on ped `id` as resources hear it (`Ped.OnDamaged`), as `dealt` shares it
/// out: `damage` is the health it takes and `armourDamage` the armour, each with what it leaves.
fn ped_hit(id: EntityId, blow: &Blow, amount: f32, dealt: &fights::Dealt) -> serde_json::Value {
    json!({
        "ped": id.get(),
        "attacker": blow.attacker,
        "weapon": blow.weapon,
        "damage": amount - dealt.from_armour,
        "health": dealt.health,
        "armourDamage": dealt.from_armour,
        "armour": dealt.armour,
        "bone": blow.bone,
        "part": fights::part(blow.bone),
    })
}

impl<L> World<L> {
    /// Bring an entity `resource` made into the world, within its `limits`; resources hear
    /// `romevi:entityCreated`.
    pub(crate) fn create_for(
        &mut self,
        resource: &str,
        (kind, model): (Kind, u64),
        body: &Body,
        detail: Detail,
        limits: ResourceLimits,
    ) -> Result<(EntityId, Decisions), Refusal> {
        let (made, made_peds) = self.entities.made_by(resource);
        if made >= limits.entities || (kind == Kind::Ped && made_peds >= limits.peds) {
            return Err(Refusal::Limit);
        }
        let id = self.entities.create_with(
            kind,
            model,
            body,
            Origin::Resource(resource.to_owned()),
            detail,
        )?;
        let mut decisions = Decisions::default();
        decisions
            .resources
            .extend(created(id, kind, model, resource));
        Ok((id, decisions))
    }

    /// `CreateVehicle`: a vehicle at rest at `body`, brought in by `resource` within its limits.
    pub(crate) fn create_vehicle(
        &mut self,
        resource: &str,
        model: u64,
        body: &Body,
        limits: ResourceLimits,
    ) -> Result<(EntityId, Decisions), Refusal> {
        self.create_for(resource, (Kind::Vehicle, model), body, Detail::None, limits)
    }

    /// `CreatePed`: a ped at rest at `at`, with all its health.
    pub(crate) fn create_ped(
        &mut self,
        resource: &str,
        model: u64,
        (at, heading): ([f32; 3], f32),
        limits: ResourceLimits,
    ) -> Result<(EntityId, Decisions), Refusal> {
        let detail = PedDetail::default();
        let body = Body {
            engine: f32::from(detail.max_health),
            body: 0.0,
            ..Body::at(at, heading)
        };
        self.create_for(
            resource,
            (Kind::Ped, model),
            &body,
            Detail::Ped(detail),
            limits,
        )
    }

    /// Resource `name` stopped: the models it kept out of the streets may come back, the rules
    /// it set for fights, explosions, projectiles, fire and game systems go, its texture
    /// replacements go, the carries it started end, its lasting fires go out, and what it made
    /// (vehicles, peds, objects) leaves the world, but what it keeps by its orphan mode (2,
    /// `SetEntityOrphanMode`). Its spectators are let go.
    pub(crate) fn resource_stopped(&mut self, name: &str) -> Decisions {
        self.set_street_model_allowed(name, None, true);
        self.set_proposal_allowed(name, None);
        self.fight_rules.stopped(name);
        self.blasts.rules.stopped(name);
        self.sight_stopped(name);
        let mut happenings = Vec::new();
        for id in self.entities.of_resource(name) {
            if self.entities.get(id).is_some_and(|entity| !entity.kept()) {
                happenings.extend(self.entities.take_out(id, Removal::ResourceStopped));
            }
        }
        let mut decisions = self.spectators_stopped(name);
        decisions.extend(self.textures.resource_stopped(name));
        told(happenings, &mut decisions);
        self.system_rules_stopped(name, &mut decisions);
        decisions.unlocks.extend(self.item_rules.stopped(name));
        self.world_events.stopped(name);
        self.event_zones.stopped(name);
        self.stop_carries_of(name, &mut decisions);
        self.lasting_fires_stopped(name, &mut decisions);
        decisions
    }

    /// Change what the server decided of ped `id`.
    pub(crate) fn set_ped(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut PedDetail),
    ) -> Result<(), Refusal> {
        if self.entities.get(id).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        self.entities.set_detail(id, |detail| {
            if let Detail::Ped(ped) = detail {
                edit(ped);
            }
        })
    }

    /// Give ped `id` a task: its simulating game starts it. Getting into a vehicle takes the
    /// seat now (refused when someone has it); getting out gives it up.
    pub(crate) fn give_task(
        &mut self,
        id: EntityId,
        task: Task,
        now: Instant,
    ) -> Result<Decisions, Refusal> {
        if !task.valid() {
            return Err(Refusal::State);
        }
        if self.entities.get(id).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        if let Some(refusal) = self.task_refused(id, &task) {
            return Err(refusal);
        }
        let happenings = self.task_seat(id, &task, now)?;
        self.entities.set_detail(id, |detail| {
            if let Detail::Ped(ped) = detail {
                ped.task = task;
                ped.task_number = ped.task_number.wrapping_add(1);
                ped.flags &= !ped_flag::TASK_ENDED;
            }
        })?;
        let mut decisions = Decisions::default();
        told(happenings, &mut decisions);
        Ok(decisions)
    }

    /// What a task does to ped `id`'s seat before it starts, or why it may not start.
    fn task_seat(
        &mut self,
        id: EntityId,
        task: &Task,
        now: Instant,
    ) -> Result<Vec<Happening>, Refusal> {
        let mut happenings = Vec::new();
        match task {
            Task::EnterVehicle { vehicle, seat } => {
                let before = self.entities.seat_of(holder(id));
                self.entities.sit_ped(id, *vehicle, *seat, now)?;
                if let Some((from, from_seat)) =
                    before.filter(|before| *before != (*vehicle, *seat))
                {
                    happenings.push(Happening::Left {
                        player: holder(id),
                        entity: from,
                        seat: from_seat,
                    });
                }
            }
            Task::LeaveVehicle { vehicle } => {
                if self
                    .entities
                    .seat_of(holder(id))
                    .is_some_and(|(inside, _)| inside == *vehicle)
                    && let Some((entity, seat)) = self.entities.leave(holder(id))
                {
                    happenings.push(Happening::Left {
                        player: holder(id),
                        entity,
                        seat,
                    });
                }
            }
            _ => {}
        }
        Ok(happenings)
    }

    /// Why ped `id` may not take `task` as it stands: on foot only, at the wheel of its vehicle
    /// only, not after or away from itself, and whom it is about is there and in its routing bucket.
    fn task_refused(&self, id: EntityId, task: &Task) -> Option<Refusal> {
        let target = match task {
            Task::Combat { target }
            | Task::Follow { target, .. }
            | Task::Flee { target }
            | Task::Ride { player: target } => Some(*target),
            _ => None,
        };
        let on_foot_only = matches!(task, Task::Flee { .. } | Task::Cower);
        if on_foot_only && self.entities.seat_of(holder(id)).is_some() {
            return Some(Refusal::InVehicle);
        }
        if let Task::Drive { vehicle, .. } | Task::DriveTo { vehicle, .. } = task
            && self.entities.seat_of(holder(id)) != Some((*vehicle, DRIVER))
        {
            return Some(Refusal::NotDriving);
        }
        let target = target?;
        if target == u64::from(id.get()) {
            return Some(Refusal::State);
        }
        if matches!(task, Task::Flee { .. }) && !self.someone(target) {
            return Some(Refusal::Unknown);
        }
        // Whom it fights, follows, flees from or rides with is in its routing bucket.
        (self.entities.bucket_of(PlayerId::new(target))
            != self.entities.get(id).map_or(0, |e| e.bucket))
        .then_some(Refusal::Bucket)
    }

    /// Whether `target` is a player in the server or a ped of the world.
    fn someone(&self, target: u64) -> bool {
        match EntityId::new(target) {
            Some(entity) => self
                .entities
                .get(entity)
                .is_some_and(|entity| entity.kind == Kind::Ped),
            None => self.players.contains_key(&PlayerId::new(target)),
        }
    }

    /// `ped:PutInVehicle`: in the seat at once (whoever had it is refused, as with a task), and
    /// standing there.
    pub(crate) fn put_ped_in_vehicle(
        &mut self,
        id: EntityId,
        (vehicle, seat): (EntityId, i8),
        now: Instant,
    ) -> Result<Decisions, Refusal> {
        self.entities.sit_ped(id, vehicle, seat, now)?;
        self.give_task(id, Task::Stand, now)
    }

    /// Set ped `id`'s health (the game's units, at most its maximum): the server's word, which
    /// its simulating game takes up. At 0 it dies (nobody's kill) and its armour goes; above 0 a
    /// dead ped lives again.
    pub(crate) fn set_ped_health(
        &mut self,
        id: EntityId,
        health: f32,
    ) -> Result<Decisions, Refusal> {
        if !health.is_finite() {
            return Err(Refusal::State);
        }
        let entity = self
            .entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Ped)
            .ok_or(Refusal::Unknown)?;
        let (_, max) = entity.health();
        let was = entity.dead();
        let health = health.clamp(0.0, max);
        // A death takes the armour, as a player's.
        let changed = if health <= 0.0 {
            Take::parts(take::ENGINE_HEALTH | take::BODY_HEALTH)
        } else {
            Take::parts(take::ENGINE_HEALTH)
        };
        self.entities.change(id, changed, |body| {
            body.engine = health;
            if health <= 0.0 {
                body.body = 0.0;
                body.flags |= ped::DEAD;
            } else {
                body.flags &= !ped::DEAD;
            }
        })?;
        let mut decisions = Decisions::default();
        if health <= 0.0 && !was {
            decisions.resources.extend(died_event(id, None, 0, 0));
        }
        Ok(decisions)
    }

    /// `ped:Revive`: dead ped `id` lives again with `health` (none: its maximum; held to 1 and
    /// its maximum), no armour and standing, its new task; resources hear `romevi:pedRevived`. A
    /// living ped is refused: its health is `set_ped_health`'s. Its dead time stops at the next
    /// maintenance, which counts only the dead.
    pub(crate) fn revive_ped(
        &mut self,
        id: EntityId,
        health: Option<f32>,
        now: Instant,
    ) -> Result<Decisions, Refusal> {
        let entity = self
            .entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Ped)
            .ok_or(Refusal::Unknown)?;
        if !entity.dead() || health.is_some_and(|health| !health.is_finite()) {
            return Err(Refusal::State);
        }
        let (_, max) = entity.health();
        let health = health.unwrap_or(max).clamp(1.0, max.max(1.0));
        let changed = Take::parts(take::ENGINE_HEALTH | take::BODY_HEALTH);
        self.entities.change(id, changed, |body| {
            body.engine = health;
            body.body = 0.0;
            body.flags &= !ped::DEAD;
        })?;
        if let Some(entity) = self.entities.get_mut(id) {
            entity.life.last_hurt = None;
        }
        let mut decisions = self.give_task(id, Task::Stand, now)?;
        decisions.resources.extend(revived(id));
        Ok(decisions)
    }

    /// Set ped `id`'s armour (0 to 1000): the server's, which hits take first (`hurt_ped`);
    /// taken up by its simulating game and every game that shows it.
    pub(crate) fn set_ped_armour(&mut self, id: EntityId, armour: f32) -> Result<(), Refusal> {
        if !armour.is_finite() {
            return Err(Refusal::State);
        }
        if self.entities.get(id).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        self.entities
            .change(id, Take::parts(take::BODY_HEALTH), |body| {
                body.body = armour.clamp(0.0, ped::MAX_HEALTH);
            })
    }

    /// `ped.task` from `member`'s game: the task numbered `number` of ped `entity` ended there.
    /// Taken from the ped's simulating game only, for its current task.
    pub(crate) fn task_ended(
        &mut self,
        member: &Requester,
        entity: u32,
        number: u16,
    ) -> Result<Decisions, Error> {
        let id = EntityId::new(u64::from(entity)).ok_or(Error::BadFrame)?;
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        let current = self.entities.get(id).is_some_and(|entity| {
            entity.simulator == Some(member.id)
                && entity.ped().is_some_and(|ped| ped.task_number == number)
        });
        let mut decisions = Decisions::default();
        if current {
            decisions.resources.extend(self.end_task(id));
        }
        Ok(decisions)
    }

    /// Ped `id`'s current task ended (once): resources hear `romevi:pedTaskEnded`.
    pub(super) fn end_task(&mut self, id: EntityId) -> Option<(u64, Event)> {
        let (name, number) = self
            .entities
            .get(id)
            .and_then(|entity| entity.ped())
            .filter(|ped| ped.flags & ped_flag::TASK_ENDED == 0)
            .map(|ped| (ped.task.name(), ped.task_number))?;
        let _ = self.entities.set_detail(id, |detail| {
            if let Detail::Ped(ped) = detail {
                ped.flags |= ped_flag::TASK_ENDED;
            }
        });
        let ended = json!({"ped": id.get(), "task": name, "number": number});
        Event::new(TASK_ENDED, vec![ended])
            .ok()
            .map(|event| (0, event))
    }

    // Relationship groups.

    /// `AddRelationshipGroup`: the group's hash (the game's hash of its name).
    pub(crate) fn add_group(&mut self, name: &str) -> Result<(u32, Decisions), Refusal> {
        if name.is_empty()
            || name.len() > MAX_GROUP_NAME
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Refusal::State);
        }
        let hash = romevi_natives::joaat(name);
        let relations = &mut self.relations;
        let changed = if relations.groups.contains_key(&hash) {
            false
        } else if relations.groups.len() >= MAX_GROUPS {
            return Err(Refusal::Limit);
        } else {
            relations.groups.insert(hash, name.to_owned());
            true
        };
        Ok((hash, self.relations_changed(changed)))
    }

    /// Set how `group` feels about `other` (0 to 5, or 255), or clear it (`None`).
    pub(crate) fn set_relationship(
        &mut self,
        relation: Option<u8>,
        group: u32,
        other: u32,
    ) -> Result<Decisions, Refusal> {
        if relation.is_some_and(|r| r > MAX_RELATION && r != NO_RELATION) {
            return Err(Refusal::State);
        }
        let relations = &mut self.relations;
        let changed = match relation {
            Some(relation) => {
                if relations.pairs.len() >= MAX_RELATIONS
                    && !relations.pairs.contains_key(&(group, other))
                {
                    return Err(Refusal::Limit);
                }
                relations.pairs.insert((group, other), relation) != Some(relation)
            }
            None => relations.pairs.remove(&(group, other)).is_some(),
        };
        Ok(self.relations_changed(changed))
    }

    /// How `group` feels about `other`, as resources set it.
    pub(crate) fn relationship(&self, group: u32, other: u32) -> Option<u8> {
        self.relations.pairs.get(&(group, other)).copied()
    }

    /// When the table `changed`, every game with a push stream gets it.
    fn relations_changed(&self, changed: bool) -> Decisions {
        let mut decisions = Decisions::default();
        if changed && let Some(order) = self.relations.order() {
            decisions.everyone.push(order);
        }
        decisions
    }
}
