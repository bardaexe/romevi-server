//! Shared vehicles, the server's side (phase 2): what the games ask (proposals, seats) is decided
//! here, what the registry did on its own is told, and resources act on vehicles through the
//! calls at the end of this file (`resources/entities.rs` makes them Lua).
//!
//! A game asks on its connection (`PUSH`): `vehicle.propose`, `vehicle.seat`, `vehicle.leave`.
//! A proposal or a seat is checked, then put to the resources (`romevi:vehicleProposed`,
//! `romevi:enteringVehicle`, which a handler refuses with `CancelEvent()`), then checked again
//! and settled. Answers and orders go to games as events on their push streams:
//!
//! - `romevi:proposal` `{reference, entity, code}`: the vehicle is shared as `entity` (0 and a
//!   [`Refusal`] code when it is not), with the proposing player at the wheel.
//! - `romevi:seat` `{entity, seat, granted, code}`: the answer to a seat asked for.
//! - `romevi:seatOrder` `{entity, seat}`: a resource puts the player in that seat; `seat` null
//!   takes them out.
//!
//! Everything else a game learns of entities (that they exist, where they are, who simulates
//! them, who sits where, that they are gone) is in its views, which repeat a change until the
//! game confirmed a view that has it.
//!
//! Resources hear, with `source` the player concerned (0 when none):
//! `romevi:entityCreated` `{entity, kind, model, creator}`, `romevi:entityRemoved`
//! `{entity, reason}`, `romevi:enteredVehicle` `{vehicle, seat, from}`, `romevi:leftVehicle`
//! `{vehicle, seat}`, `romevi:entitySimulatorChanged` `{entity, simulator, previous,
//! generation}` and `romevi:vehicleDestroyed` `{vehicle}`.

use std::time::{Duration, Instant};

use romevi_session::entity::{Body, EntityId, Kind, status};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, Error, PlayerId};
use serde_json::{Value, json};

use crate::entities::{self, Entity, Happening, Origin, Orphan, Presence, Refusal, Removal};
use crate::referee::Decisions;
use crate::{Lobby, Requester, Shared};

const PROPOSAL: &str = "romevi:proposal";
const SEAT: &str = "romevi:seat";
const SEAT_ORDER: &str = "romevi:seatOrder";
const VEHICLE_PROPOSED: &str = "romevi:vehicleProposed";
const ENTERING: &str = "romevi:enteringVehicle";
const ENTERED: &str = "romevi:enteredVehicle";
/// The events a handler may refuse with `CancelEvent()`: what [`Pending::event`] raises.
pub(crate) const CANCELLABLE: [&str; 4] = [
    VEHICLE_PROPOSED,
    ENTERING,
    crate::props::PICKING_UP,
    crate::streets::STREET_ENTITY,
];
const LEFT: &str = "romevi:leftVehicle";
const CREATED: &str = "romevi:entityCreated";
const REMOVED: &str = "romevi:entityRemoved";
const SIMULATOR: &str = "romevi:entitySimulatorChanged";
const DESTROYED: &str = "romevi:vehicleDestroyed";

/// A decision the resources are asked about first.
#[derive(Debug)]
pub(crate) enum Pending {
    Propose {
        player: PlayerId,
        connection: u64,
        reference: u32,
        model: u64,
        body: Body,
        seat: i8,
    },
    Seat {
        player: PlayerId,
        connection: u64,
        entity: EntityId,
        seat: i8,
    },
    /// A pickup the player's game takes (phase 4, `crate::props`).
    Pickup {
        player: PlayerId,
        connection: u64,
        entity: EntityId,
        model: u64,
    },
}

/// A model key as scripts see it: the same 64 bits, as Lua's integer.
fn model_value(model: u64) -> i64 {
    model as i64
}

fn event(name: &str, body: Value) -> Option<Event> {
    Event::new(name, vec![body]).ok()
}

/// `romevi:seatOrder`: a player's game puts them in `seat` of `entity`, or (none) out of it.
pub(crate) fn seat_order(entity: EntityId, seat: Option<i8>) -> Option<Event> {
    event(SEAT_ORDER, json!({"entity": entity.get(), "seat": seat}))
}

impl Pending {
    pub(crate) fn player(&self) -> PlayerId {
        match self {
            Self::Propose { player, .. }
            | Self::Seat { player, .. }
            | Self::Pickup { player, .. } => *player,
        }
    }

    fn connection(&self) -> u64 {
        match self {
            Self::Propose { connection, .. }
            | Self::Seat { connection, .. }
            | Self::Pickup { connection, .. } => *connection,
        }
    }

    /// The event the resources may cancel: one of [`CANCELLABLE`].
    pub(crate) fn event(&self) -> Event {
        let (name, body) = match self {
            Self::Propose { model, body, .. } => (
                VEHICLE_PROPOSED,
                json!({
                    "model": model_value(*model),
                    "position": body.position,
                    "heading": body.heading(),
                }),
            ),
            Self::Seat { entity, seat, .. } => {
                (ENTERING, json!({"vehicle": entity.get(), "seat": seat}))
            }
            Self::Pickup { entity, model, .. } => (
                crate::props::PICKING_UP,
                json!({"pickup": entity.get(), "model": model_value(*model)}),
            ),
        };
        debug_assert!(CANCELLABLE.contains(&name));
        Event::new(name, vec![body]).unwrap_or_else(|_| Event {
            name: name.to_owned(),
            args: Vec::new(),
        })
    }

    /// The answer when it is refused.
    fn refused(&self, code: Refusal, decisions: &mut Decisions) {
        let answer = match self {
            Self::Propose { reference, .. } => event(
                PROPOSAL,
                json!({"reference": reference, "entity": 0, "code": code as u32}),
            ),
            Self::Seat { entity, seat, .. } => event(
                SEAT,
                json!({"entity": entity.get(), "seat": seat, "granted": false, "code": code as u32}),
            ),
            Self::Pickup { entity, .. } => crate::props::answer(*entity, Some(code)),
        };
        if let Some(answer) = answer {
            decisions.order([self.player()], &answer);
        }
    }
}

/// What the registry did, told: resources hear every one.
pub(crate) fn told(happenings: Vec<Happening>, decisions: &mut Decisions) {
    for happening in happenings {
        let told = match happening {
            Happening::Simulator {
                entity,
                from,
                to,
                generation,
            } => event(
                SIMULATOR,
                json!({
                    "entity": entity.get(),
                    "simulator": to.map(PlayerId::get),
                    "previous": from.map(PlayerId::get),
                    "generation": generation,
                }),
            )
            .map(|event| (to.map_or(0, PlayerId::get), event)),
            Happening::Left {
                player,
                entity,
                seat,
            } => match EntityId::new(player.get()) {
                Some(ped) => crate::npcs::left_vehicle(ped, entity, seat),
                None => event(LEFT, json!({"vehicle": entity.get(), "seat": seat}))
                    .map(|event| (player.get(), event)),
            },
            Happening::Removed { entity, reason } => event(
                REMOVED,
                json!({"entity": entity.get(), "reason": reason.name()}),
            )
            .map(|event| (0, event)),
            Happening::Destroyed { entity } => {
                event(DESTROYED, json!({"vehicle": entity.get()})).map(|event| (0, event))
            }
            Happening::Died {
                entity,
                killer,
                weapon,
                // A death in the ped's own game: no blow the server took, so no bone.
            } => crate::npcs::died_event(entity, killer, weapon, 0),
            Happening::Respawned { entity } => crate::props::respawned(entity),
            // The game's own business: only it is told.
            Happening::Populate {
                player,
                cells,
                limits,
            } => {
                if let Some(event) = crate::streets::populate_event(&cells, limits) {
                    decisions.order([player], &event);
                }
                None
            }
        };
        decisions.resources.extend(told);
    }
}

fn entered(
    player: PlayerId,
    entity: EntityId,
    seat: i8,
    from: Option<(EntityId, i8)>,
) -> Option<(u64, Event)> {
    let from = from.filter(|(id, _)| *id == entity).map(|(_, seat)| seat);
    event(
        ENTERED,
        json!({"vehicle": entity.get(), "seat": seat, "from": from}),
    )
    .map(|event| (player.get(), event))
}

impl Shared {
    /// Whether `id`'s game is in the server's world now.
    pub(crate) fn in_world(&self, lobby: &Lobby, id: PlayerId) -> bool {
        let requires_spawn = self.requires_spawn();
        lobby.seats.get(&id).is_some_and(|seat| {
            seat.left.is_none()
                && seat.connection != 0
                && seat.loaded == Some(lobby.world_epoch)
                && (!requires_spawn || seat.spawned)
        })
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

    /// Everyone on the server, as the registry needs them.
    pub(crate) fn presences(&self, lobby: &Lobby, now: Instant) -> Vec<Presence> {
        lobby
            .players
            .keys()
            .map(|id| {
                let heard = lobby.seats.get(id).and_then(|seat| seat.heard);
                Presence {
                    id: *id,
                    position: lobby.pose(*id).map(|pose| pose.position()),
                    active: self.in_world(lobby, *id)
                        && heard.is_some_and(|heard| {
                            now.saturating_duration_since(heard) < entities::SILENT
                        }),
                }
            })
            .collect()
    }

    /// Hand over, give up seats, let abandoned entities go: at most every
    /// [`entities::MAINTAIN_EVERY`].
    pub(crate) fn maintain_entities(&self, lobby: &mut Lobby, now: Instant) -> Vec<Happening> {
        if !lobby.entities.due(now) {
            return Vec::new();
        }
        let presences = self.presences(lobby, now);
        let lifetimes = self.lifetimes();
        lobby.entities.maintain(now, &presences, lifetimes)
    }

    /// Where `member` is, if they hold their seat and are in the world.
    pub(crate) fn member_at(
        &self,
        lobby: &Lobby,
        player: PlayerId,
        connection: u64,
    ) -> Result<Option<[f32; 3]>, Refusal> {
        let held = lobby
            .seats
            .get(&player)
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none());
        if !held || !self.in_world(lobby, player) {
            return Err(Refusal::Absent);
        }
        Ok(lobby.pose(player).map(|pose| pose.position()))
    }

    /// Whether `pending` may go ahead as things stand.
    fn check(&self, lobby: &Lobby, pending: &Pending) -> Result<(), Refusal> {
        let at = self.member_at(lobby, pending.player(), pending.connection())?;
        match pending {
            Pending::Propose {
                player,
                model,
                body,
                seat,
                ..
            } => {
                if *seat != DRIVER || lobby.entities.seat_of(*player).is_some() {
                    return Err(Refusal::Seat);
                }
                // A routing bucket in lockdown takes no vehicle a game brings in.
                let bucket = lobby.entities.routing.bucket_of(*player);
                if !lobby.entities.routing.lockdown(bucket).vehicles() {
                    return Err(Refusal::Resource);
                }
                if *model == 0 || !body.valid() {
                    return Err(Refusal::State);
                }
                let at = at.ok_or(Refusal::Absent)?;
                if entities::distance(at, body.position) > entities::SEAT_REACH {
                    return Err(Refusal::TooFar);
                }
                if lobby.entities.len() >= entities::MAX_ENTITIES
                    || lobby.entities.brought_by(*player) >= entities::MAX_PROPOSED
                {
                    return Err(Refusal::Limit);
                }
                Ok(())
            }
            Pending::Seat {
                player,
                entity,
                seat,
                ..
            } => lobby.entities.may_sit(*player, *entity, *seat, at),
            Pending::Pickup { player, entity, .. } => {
                crate::props::may_take(lobby, *player, *entity, at)
            }
        }
    }

    /// `vehicle.propose` from `member`'s game.
    pub(crate) fn propose(
        &self,
        member: &Requester,
        reference: u32,
        model: u64,
        body: Body,
        seat: i8,
    ) -> Result<(), Error> {
        self.ask(Pending::Propose {
            player: member.id,
            connection: member.connection,
            reference,
            model,
            body,
            seat,
        });
        Ok(())
    }

    /// `vehicle.seat` from `member`'s game.
    pub(crate) fn ask_seat(&self, member: &Requester, entity: u32, seat: i8) -> Result<(), Error> {
        let Some(entity) = EntityId::new(u64::from(entity)) else {
            return Err(Error::BadFrame);
        };
        self.ask(Pending::Seat {
            player: member.id,
            connection: member.connection,
            entity,
            seat,
        });
        Ok(())
    }

    /// Check a decision, then put it to the resources (or settle it at once without them).
    pub(crate) fn ask(&self, pending: Pending) {
        let checked = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            self.check(&lobby, &pending)
        };
        if let Err(code) = checked {
            let mut decisions = Decisions::default();
            pending.refused(code, &mut decisions);
            self.send(decisions);
            return;
        }
        match self.resources.get() {
            Some(service) => {
                if let Err(pending) = service.decide(pending) {
                    warn!(
                        "vehicle",
                        "the resources' queue is full; a vehicle decision was refused"
                    );
                    let mut decisions = Decisions::default();
                    pending.refused(Refusal::Busy, &mut decisions);
                    self.send(decisions);
                }
            }
            None => self.settle(pending, false),
        }
    }

    /// The resources answered (`refused` if one cancelled): check again, and decide.
    pub(crate) fn settle(&self, pending: Pending, refused: bool) {
        let mut decisions = Decisions::default();
        let now = Instant::now();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let checked = if refused {
                Err(Refusal::Resource)
            } else {
                self.check(&lobby, &pending)
            };
            match checked {
                Err(code) => pending.refused(code, &mut decisions),
                Ok(()) => self.apply(&mut lobby, &pending, now, &mut decisions),
            }
        }
        self.send(decisions);
    }

    fn apply(&self, lobby: &mut Lobby, pending: &Pending, now: Instant, decisions: &mut Decisions) {
        match pending {
            Pending::Pickup { player, entity, .. } => {
                crate::props::taken(lobby, *player, *entity, now, decisions)
            }
            Pending::Propose {
                player,
                reference,
                model,
                body,
                ..
            } => {
                let created =
                    lobby
                        .entities
                        .create(Kind::Vehicle, *model, body, Origin::Player(*player));
                let id = match created {
                    Ok(id) => id,
                    Err(code) => return pending.refused(code, decisions),
                };
                let sat = match lobby.entities.sit(*player, id, DRIVER, None, true, now) {
                    Ok(sat) => sat,
                    Err(code) => {
                        lobby.entities.remove(id);
                        return pending.refused(code, decisions);
                    }
                };
                info!(
                    "vehicle",
                    "{} brought a vehicle into the world · #{} · entity {id}",
                    lobby.name(*player),
                    player.get()
                );
                if let Some(answer) = event(
                    PROPOSAL,
                    json!({"reference": reference, "entity": id.get(), "code": 0}),
                ) {
                    decisions.order([*player], &answer);
                }
                decisions.resources.extend(
                    event(
                        CREATED,
                        json!({
                            "entity": id.get(),
                            "kind": Kind::Vehicle.name(),
                            "model": model_value(*model),
                            "creator": player.get(),
                        }),
                    )
                    .map(|event| (player.get(), event)),
                );
                decisions
                    .resources
                    .extend(entered(*player, id, DRIVER, None));
                told(sat.happenings, decisions);
            }
            Pending::Seat {
                player,
                entity,
                seat,
                ..
            } => {
                let at = lobby.pose(*player).map(|pose| pose.position());
                match lobby.entities.sit(*player, *entity, *seat, at, false, now) {
                    Err(code) => pending.refused(code, decisions),
                    Ok(sat) => {
                        if let Some(answer) = event(
                            SEAT,
                            json!({"entity": entity.get(), "seat": seat, "granted": true, "code": 0}),
                        ) {
                            decisions.order([*player], &answer);
                        }
                        if let Some((before, _)) = sat.from.filter(|(id, _)| id != entity) {
                            let seat = sat.from.map_or(0, |(_, seat)| seat);
                            told(
                                vec![Happening::Left {
                                    player: *player,
                                    entity: before,
                                    seat,
                                }],
                                decisions,
                            );
                        }
                        if sat.from != Some((*entity, *seat)) {
                            decisions
                                .resources
                                .extend(entered(*player, *entity, *seat, sat.from));
                        }
                        told(sat.happenings, decisions);
                    }
                }
            }
        }
    }

    /// `vehicle.leave` from `member`'s game: its player is out of `entity`.
    pub(crate) fn left_vehicle(&self, member: &Requester, entity: u32) -> Result<(), Error> {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let held = lobby
                .seats
                .get(&member.id)
                .is_some_and(|seat| seat.connection == member.connection);
            if !held {
                return Err(Error::Key);
            }
            if lobby
                .entities
                .seat_of(member.id)
                .is_some_and(|(id, _)| id.get() == entity)
                && let Some((id, seat)) = lobby.entities.leave(member.id)
            {
                told(
                    vec![Happening::Left {
                        player: member.id,
                        entity: id,
                        seat,
                    }],
                    &mut decisions,
                );
            }
        }
        self.send(decisions);
        Ok(())
    }

    // What resources do with entities.

    /// `CreateVehicle`: a vehicle at rest at `body`, brought in by `resource` (within its
    /// limits, `crate::npcs`).
    pub(crate) fn create_vehicle(
        &self,
        resource: &str,
        model: u64,
        body: &Body,
    ) -> Result<EntityId, Refusal> {
        self.create_for(
            resource,
            Kind::Vehicle,
            model,
            body,
            romevi_session::entity::Detail::None,
        )
    }

    /// `DeleteEntity`: whether it was there.
    pub(crate) fn delete_entity(&self, id: EntityId) -> bool {
        let happenings = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.take_out(id, Removal::Deleted)
        };
        if happenings.is_empty() {
            return false;
        }
        let mut decisions = Decisions::default();
        told(happenings, &mut decisions);
        self.send(decisions);
        true
    }

    /// Read an entity.
    pub(crate) fn with_entity<T>(
        &self,
        id: EntityId,
        read: impl FnOnce(&Entity) -> T,
    ) -> Option<T> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.get(id).map(read)
    }

    /// Every vehicle, by id.
    pub(crate) fn vehicles(&self) -> Vec<EntityId> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .entities
            .all()
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.id)
            .collect()
    }

    /// Change an entity's state: the server's word over its simulator's.
    pub(crate) fn change_entity(
        &self,
        id: EntityId,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.change(id, edit)
    }

    pub(crate) fn lock_vehicle(&self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_locked(id, locked)
    }

    pub(crate) fn set_orphan(&self, id: EntityId, orphan: Orphan) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_orphan(id, orphan)
    }

    /// The vehicle and seat `player` has.
    pub(crate) fn vehicle_of(&self, player: PlayerId) -> Option<(EntityId, i8)> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.seat_of(player)
    }

    /// `SetPedIntoVehicle`: put `player` in `seat` of `id`, whoever had it; their game is
    /// ordered to.
    pub(crate) fn put_in_vehicle(
        &self,
        player: PlayerId,
        id: EntityId,
        seat: i8,
    ) -> Result<(), Refusal> {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if !self.in_world(&lobby, player) {
                return Err(Refusal::Absent);
            }
            let sat = lobby
                .entities
                .sit(player, id, seat, None, true, Instant::now())?;
            if let Some(order) = event(SEAT_ORDER, json!({"entity": id.get(), "seat": seat})) {
                decisions.order([player], &order);
            }
            for happening in &sat.happenings {
                if let Happening::Left {
                    player: displaced,
                    entity,
                    ..
                } = happening
                    && let Some(order) = event(
                        SEAT_ORDER,
                        json!({"entity": entity.get(), "seat": Value::Null}),
                    )
                {
                    decisions.order([*displaced], &order);
                }
            }
            if let Some((before, from_seat)) = sat.from.filter(|(before, _)| *before != id) {
                told(
                    vec![Happening::Left {
                        player,
                        entity: before,
                        seat: from_seat,
                    }],
                    &mut decisions,
                );
            }
            if sat.from != Some((id, seat)) {
                decisions
                    .resources
                    .extend(entered(player, id, seat, sat.from));
            }
            told(sat.happenings, &mut decisions);
        }
        self.send(decisions);
        Ok(())
    }

    /// `TaskLeaveVehicle`: take `player` out of `id`; their game is ordered to. Whether they
    /// were in it.
    pub(crate) fn take_out_of_vehicle(&self, player: PlayerId, id: EntityId) -> bool {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if lobby
                .entities
                .seat_of(player)
                .is_none_or(|(entity, _)| entity != id)
            {
                return false;
            }
            let Some((entity, seat)) = lobby.entities.leave(player) else {
                return false;
            };
            if let Some(order) = event(
                SEAT_ORDER,
                json!({"entity": entity.get(), "seat": Value::Null}),
            ) {
                decisions.order([player], &order);
            }
            told(
                vec![Happening::Left {
                    player,
                    entity,
                    seat,
                }],
                &mut decisions,
            );
        }
        self.send(decisions);
        true
    }

    // Vehicles hurt and wrecked by the server. An explosion's damage to a shared vehicle is
    // its simulating game's (its reports, and the explosion it claims: `blasts/orders.rs`);
    // these are for the server's own word.

    /// The vehicles within `radius` of `at`, with their distance.
    #[allow(
        dead_code,
        reason = "no caller yet: explosions leave vehicles to their games"
    )]
    pub(crate) fn vehicles_near(&self, at: [f32; 3], radius: f32) -> Vec<(EntityId, f32)> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .entities
            .near(at, radius)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| (entity.id, entities::distance(at, entity.position())))
            .filter(|(_, distance)| *distance <= radius)
            .collect()
    }

    /// Lower a vehicle's engine and body health by these amounts (the game's units). At an
    /// engine health of -4000 it is wrecked ([`Shared::wreck_vehicle`]). Like every change a
    /// resource makes, its simulating game takes the new state up. Whether it is wrecked now.
    #[allow(
        dead_code,
        reason = "no caller yet: explosions leave vehicles to their games"
    )]
    pub(crate) fn damage_vehicle(
        &self,
        id: EntityId,
        engine: f32,
        body: f32,
    ) -> Result<bool, Refusal> {
        if !engine.is_finite() || !body.is_finite() || engine < 0.0 || body < 0.0 {
            return Err(Refusal::State);
        }
        let mut wrecked = false;
        self.change_entity(id, |state| {
            state.engine = (state.engine - engine).max(-4000.0);
            state.body = (state.body - body).max(0.0);
            wrecked = state.engine <= -4000.0 && state.flags & status::DESTROYED == 0;
        })?;
        if wrecked {
            self.wreck_vehicle(id)?;
        }
        Ok(wrecked)
    }

    /// Wreck a vehicle: destroyed, no health left. Resources hear `romevi:vehicleDestroyed`.
    pub(crate) fn wreck_vehicle(&self, id: EntityId) -> Result<(), Refusal> {
        let mut was = false;
        self.change_entity(id, |state| {
            was = state.flags & status::DESTROYED != 0;
            state.flags |= status::DESTROYED;
            state.flags &= !status::ENGINE;
            state.engine = -4000.0;
            state.body = 0.0;
        })?;
        if !was {
            let mut decisions = Decisions::default();
            decisions
                .resources
                .extend(event(DESTROYED, json!({"vehicle": id.get()})).map(|event| (0, event)));
            self.send(decisions);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
