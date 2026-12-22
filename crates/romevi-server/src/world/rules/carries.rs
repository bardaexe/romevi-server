// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Carries (`crate::world::carries` holds the rules): a resource's `player:Carry` and
//! `player:Drop`, the checks after every sync, and the ends a teleport, a bucket change or a
//! stopped resource bring. Every change tells every game the whole list and the resources a
//! hook's event.
use romevi_session::resource::Event;
use romevi_session::{PlayerId, action};
use serde_json::json;

use crate::world::World;
use crate::world::carries::{
    Body, CARRY_ENDED, CARRY_STARTED, Carries, Carry, Ended, Party, Refused,
};
use crate::world::decisions::Decisions;

impl<L> World<L> {
    /// Why player `id` cannot be in a new carry before the checks of [`Carries::admit`]: gone
    /// or not in the world.
    fn absent(&self, id: PlayerId, requires_spawn: bool) -> Option<Refused> {
        match self.seats.get(&id) {
            None => Some(Refused::Gone),
            Some(seat) if seat.left.is_some() => Some(Refused::Gone),
            Some(_) if self.carry_body(id, requires_spawn).is_none() => Some(Refused::NotSpawned),
            Some(_) => None,
        }
    }

    /// What the checks of a carry know of player `id`; none when they are not in the world: no
    /// seat, a connection that ended, no pose, or (`requires_spawn`) not spawned.
    fn carry_body(&self, id: PlayerId, requires_spawn: bool) -> Option<Body> {
        let seat = self.seats.get(&id)?;
        if seat.left.is_some() || (requires_spawn && !seat.spawned) {
            return None;
        }
        let pose = self.pose(id)?;
        let riding = pose.ride().is_some() || pose.action().has(action::IN_VEHICLE);
        Some(Body {
            at: pose.position(),
            alive: !seat.standing.dead(),
            bucket: self.entities.routing.bucket_of(id),
            in_vehicle: riding || self.entities.seat_of(id).is_some(),
        })
    }

    /// Player `id` as a carry keeps them: their id, name and account.
    fn party(&self, id: PlayerId) -> Party {
        Party {
            id: id.get(),
            name: self.name(id),
            account: self.seats.get(&id).and_then(|seat| seat.account.clone()),
        }
    }

    /// Resource `resource`'s `carrier:Carry(carried)`: the carry starts when the checks allow
    /// it ([`Carries::admit`]), and every game is told.
    pub(crate) fn carry(
        &mut self,
        carrier: PlayerId,
        carried: PlayerId,
        resource: &str,
        requires_spawn: bool,
    ) -> Result<Decisions, Refused> {
        if carrier != carried
            && let Some(refused) = self
                .absent(carrier, requires_spawn)
                .or_else(|| self.absent(carried, requires_spawn))
        {
            return Err(refused);
        }
        let bodies = (
            (carrier.get(), self.carry_body(carrier, requires_spawn)),
            (carried.get(), self.carry_body(carried, requires_spawn)),
        );
        self.carries.admit(bodies.0, bodies.1)?;
        self.carries.start(Carry {
            carrier: self.party(carrier),
            carried: self.party(carried),
            resource: resource.to_owned(),
        });
        info!(
            "player",
            "{} carries {} · #{} #{}",
            self.name(carrier),
            self.name(carried),
            carrier.get(),
            carried.get()
        );
        let mut decisions = Decisions::default();
        decisions.everyone.push(self.carries.order());
        if let Ok(event) = Event::new(
            CARRY_STARTED,
            vec![json!(carrier.get()), json!(carried.get())],
        ) {
            decisions.resources.push((carrier.get(), event));
        }
        Ok(decisions)
    }

    /// The carry player `id` is in (carrying or carried) ends as `why`; nothing when they are in
    /// none.
    pub(crate) fn end_carry(&mut self, id: PlayerId, why: Ended, decisions: &mut Decisions) {
        let Some(carry) = self.carries.take(id.get()) else {
            return;
        };
        self.carry_ended(carry, why, decisions);
    }

    /// A resource's `player:Drop`: the carry player `id` is in ends. None when there is none.
    pub(crate) fn drop_carry(&mut self, id: PlayerId) -> Option<Decisions> {
        self.carries.of(id.get())?;
        let mut decisions = Decisions::default();
        self.end_carry(id, Ended::Dropped, &mut decisions);
        Some(decisions)
    }

    /// The carry each player is in, as `(carrier, carried)`.
    pub(crate) fn carry_of(&self, id: PlayerId) -> Option<(u64, u64)> {
        self.carries
            .of(id.get())
            .map(|carry| (carry.carrier.id, carry.carried.id))
    }

    /// After a sync: every carry whose two players no longer hold it ends
    /// ([`Carries::broken`]).
    pub(crate) fn check_carries(&mut self, requires_spawn: bool) -> Decisions {
        let mut decisions = Decisions::default();
        for (carrier, carried) in self.carries.pairs() {
            let body = |id: u64| self.carry_body(PlayerId::new(id), requires_spawn);
            if let Some(why) = Carries::broken(body(carrier), body(carried)) {
                self.end_carry(PlayerId::new(carried), why, &mut decisions);
            }
        }
        decisions
    }

    /// Resource `resource` stopped: the carries it started end.
    pub(crate) fn stop_carries_of(&mut self, resource: &str, decisions: &mut Decisions) {
        for carried in self.carries.of_resource(resource) {
            self.end_carry(PlayerId::new(carried), Ended::Stopped, decisions);
        }
    }

    /// `carry` ended as `why`: every game is told the list, the resources the hook's event.
    fn carry_ended(&mut self, carry: Carry, why: Ended, decisions: &mut Decisions) {
        info!(
            "player",
            "{} no longer carries {} ({}) · #{} #{}",
            carry.carrier.name,
            carry.carried.name,
            why.word(),
            carry.carrier.id,
            carry.carried.id
        );
        decisions.everyone.push(self.carries.order());
        let side =
            |party: &Party| json!({ "id": party.id, "name": party.name, "account": party.account });
        let args = vec![
            side(&carry.carrier),
            side(&carry.carried),
            json!(why.word()),
        ];
        if let Ok(event) = Event::new(CARRY_ENDED, args) {
            decisions.resources.push((carry.carrier.id, event));
        }
    }
}
