// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' ammunition (`crate::world::ammo`): what resources give and take, what a shot takes,
//! and what the games say of it.
use std::time::Instant;

use romevi_session::entity::{EntityId, Kind};
use romevi_session::packet::ToServer;
use romevi_session::{Error, PlayerId};

use crate::world::ammo::{
    self, Cause, FIRST_LOAD, FROM_PED, Gain, KEEP_EVERY, LOAD_WITHIN, MAX_ROUNDS, MOST_GAINED,
    PED_REACH, Trigger,
};
use crate::world::decisions::Decisions;
use crate::world::entities;
use crate::world::roster::Requester;
use crate::world::{Moment, World};

impl<L> World<L> {
    /// What `weapon` takes, for `player`: what enough games agree on, else their own game's word.
    fn ammo_of(&self, player: PlayerId, weapon: u32) -> Option<u32> {
        let own = || self.seats.get(&player)?.pouch.type_of(weapon);
        self.ammo_types.agreed(weapon).or_else(own)
    }

    /// The order that starts `player`'s session with the rounds `kept` of an earlier visit; those
    /// of this one, when a connection was only lost. None for a player not here.
    pub(crate) fn open_pouch(
        &mut self,
        player: PlayerId,
        kept: &[(u32, u32)],
        now: Instant,
    ) -> Option<romevi_session::Order> {
        let pouch = &mut self.seats.get_mut(&player)?.pouch;
        if !pouch.opened {
            pouch.opened = true;
            for (ammo, rounds) in kept {
                pouch.change(*ammo, i64::from(*rounds), now);
            }
            (pouch.changed, pouch.kept_at) = (false, Some(now));
        }
        Some(ammo::opening(&pouch.all()))
    }

    /// Whether `player`'s rounds of an earlier visit are still to be read.
    pub(crate) fn pouch_closed(&self, player: PlayerId) -> bool {
        self.seats
            .get(&player)
            .is_some_and(|seat| !seat.pouch.opened)
    }

    /// What `player`'s game lost and nobody asked for since is taken over by `now`: before their
    /// rounds are read.
    pub(crate) fn settle_ammo(&mut self, player: PlayerId, now: Instant) {
        if let Some(seat) = self.seats.get_mut(&player) {
            seat.pouch.settle_all(now);
        }
    }

    /// The rounds `player` has for `weapon`.
    pub(crate) fn ammo(&self, player: PlayerId, weapon: u32) -> Option<u32> {
        let pouch = &self.seats.get(&player)?.pouch;
        Some(match self.ammo_of(player, weapon) {
            Some(ammo) => pouch.rounds(ammo),
            None => pouch.waiting(weapon),
        })
    }

    /// Every type `player` has rounds of.
    pub(crate) fn all_ammo(&self, player: PlayerId) -> Vec<(u32, u32)> {
        self.seats
            .get(&player)
            .map(|seat| seat.pouch.all())
            .unwrap_or_default()
    }

    /// A resource gives `player` `by` rounds for `weapon`, or takes them (negative): kept here,
    /// then ordered to their game. Refused for a player not here.
    pub(crate) fn give_ammo(
        &mut self,
        player: PlayerId,
        weapon: u32,
        by: i64,
        now: Instant,
    ) -> Result<Decisions, &'static str> {
        let ammo = self.ammo_of(player, weapon);
        let seat = self
            .seats
            .get_mut(&player)
            .filter(|seat| seat.left.is_none())
            .ok_or("no such player")?;
        let mut decisions = Decisions::default();
        match ammo {
            Some(0) => {}
            Some(ammo) => {
                let (old, new) = seat.pouch.change(ammo, by, now);
                let moved = i64::from(new) - i64::from(old);
                if moved != 0 {
                    decisions.order([player], &ammo::by_type(ammo, moved));
                }
                let told = ammo::changed(player, ammo, (old, new), Cause::Script);
                decisions.resources.extend(told);
            }
            None => {
                let before = seat.pouch.waiting(weapon);
                seat.pouch.wait(weapon, by);
                let moved = i64::from(seat.pouch.waiting(weapon)) - i64::from(before);
                if moved != 0 {
                    decisions.order([player], &ammo::by_weapon(weapon, moved));
                }
            }
        }
        self.keep_pouch(player, now, true, &mut decisions);
        Ok(decisions)
    }

    /// A resource sets `player`'s rounds for `weapon` to `rounds`.
    pub(crate) fn set_ammo(
        &mut self,
        player: PlayerId,
        weapon: u32,
        rounds: u32,
        now: Instant,
    ) -> Result<Decisions, &'static str> {
        self.settle_ammo(player, now);
        let has = self.ammo(player, weapon).ok_or("no such player")?;
        let by = i64::from(rounds.min(MAX_ROUNDS)) - i64::from(has);
        self.give_ammo(player, weapon, by, now)
    }

    /// `weapon` is given to `player` without a number of rounds: what the game gives it with is
    /// theirs.
    pub(crate) fn expect_load(&mut self, player: PlayerId, weapon: u32, now: Instant) {
        if let Some(seat) = self.seats.get_mut(&player) {
            seat.pouch.expect_load(weapon, now + LOAD_WITHIN);
        }
    }

    /// A round of `player`'s for a shot or a launch with `weapon`; false when there is none. One
    /// fired from a vehicle's own weapon is the vehicle's.
    pub(super) fn spend_round(
        &mut self,
        player: PlayerId,
        (weapon, trigger): (u32, Trigger),
        in_hand: bool,
        now: Instant,
    ) -> bool {
        let ammo = self.ammo_of(player, weapon);
        if ammo.is_none() && !in_hand {
            // A vehicle that is not shared is that game's own: no number was set for it.
            let vehicle = self.entities.seat_of(player);
            return vehicle.is_none_or(|(id, _)| self.spend_vehicle_round(id, weapon));
        }
        self.seats
            .get_mut(&player)
            .is_none_or(|seat| seat.pouch.fire(weapon, ammo, trigger, now))
    }

    /// A round of vehicle `id`'s `weapon`: always there while no resource set a number.
    fn spend_vehicle_round(&mut self, id: EntityId, weapon: u32) -> bool {
        let rounds = self
            .entities
            .get_mut(id)
            .and_then(|vehicle| vehicle.weapon_ammo.get_mut(&weapon));
        match rounds {
            None => true,
            Some(0) => false,
            Some(rounds) => {
                *rounds -= 1;
                true
            }
        }
    }

    /// `vehicle:SetWeaponAmmo`: vehicle `id`'s `weapon` has `rounds` left; none for no end.
    pub(crate) fn set_vehicle_ammo(
        &mut self,
        id: EntityId,
        weapon: u32,
        rounds: Option<u32>,
    ) -> Result<(), entities::Refusal> {
        let vehicle = self
            .entities
            .get_mut(id)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .ok_or(entities::Refusal::Unknown)?;
        match rounds {
            Some(rounds) => vehicle.weapon_ammo.insert(weapon, rounds.min(MAX_ROUNDS)),
            None => vehicle.weapon_ammo.remove(&weapon),
        };
        Ok(())
    }

    /// What `member`'s game says of its player's ammunition (`ammo.type`, `ammo.gained`,
    /// `ammo.report`).
    pub(crate) fn ammo_said(
        &mut self,
        member: &Requester,
        packet: &ToServer,
        moment: Moment,
    ) -> Result<Decisions, Error> {
        let seat = self
            .seats
            .get_mut(&member.id)
            .filter(|seat| seat.held_by(member))
            .ok_or(Error::Key)?;
        let mut decisions = Decisions::default();
        let now = moment.now;
        match *packet {
            ToServer::AmmoType { weapon, ammo } if weapon != 0 => {
                if let Some(account) = &seat.account {
                    self.ammo_types.said(weapon, ammo, account);
                }
                let ammo = self.ammo_types.agreed(weapon).unwrap_or(ammo);
                seat.pouch.said(weapon, ammo, now);
            }
            ToServer::AmmoGained { ammo, rounds } if ammo != 0 && rounds != 0 => {
                self.gained(member.id, (ammo, rounds), now, &mut decisions);
            }
            ToServer::AmmoReport { ammo, rounds } => seat.pouch.lower(ammo, rounds, now),
            _ => {}
        }
        self.keep_pouch(member.id, now, false, &mut decisions);
        Ok(decisions)
    }

    /// The game's own world gave `player` `rounds` of `ammo`. They are theirs at once, so a shot
    /// with them counts; what neither a first load nor a fallen person explains is put to the
    /// resources, and what is too many is taken back.
    fn gained(
        &mut self,
        player: PlayerId,
        (ammo, rounds): (u32, u32),
        now: Instant,
        decisions: &mut Decisions,
    ) {
        let first = self
            .seats
            .get_mut(&player)
            .is_some_and(|seat| seat.pouch.first_load(ammo, now));
        let free = if first {
            FIRST_LOAD
        } else if self.fallen_near(player, ammo) {
            FROM_PED
        } else {
            0
        };
        let kept = rounds.min(free);
        let asked = (rounds - kept).min(if free > 0 { 0 } else { MOST_GAINED });
        let Some(seat) = self.seats.get_mut(&player) else {
            return;
        };
        let (old, new) = seat.pouch.change(ammo, i64::from(kept + asked), now);
        let back = i64::from(rounds) - (i64::from(new) - i64::from(old));
        if back > 0 {
            decisions.order([player], &ammo::by_type(ammo, -back));
        }
        if asked > 0 {
            decisions.gains.push(Gain {
                player,
                ammo,
                rounds: new - old,
                old,
            });
        } else {
            let told = ammo::changed(player, ammo, (old, new), Cause::Gain);
            decisions.resources.extend(told);
        }
    }

    /// Whether a shared person who had a weapon that takes `ammo` lies dead near `player`, whose
    /// rounds nobody took yet; they are taken now.
    fn fallen_near(&mut self, player: PlayerId, ammo: u32) -> bool {
        let Some(at) = self.pose(player).map(|pose| pose.position()) else {
            return false;
        };
        let bucket = self.entities.bucket_of(player);
        let fallen = self
            .entities
            .near(at, PED_REACH)
            .filter(|ped| ped.kind == Kind::Ped && ped.dead() && ped.bucket == bucket)
            .filter(|ped| !ped.life.looted)
            .filter(|ped| entities::distance(at, ped.position()) <= PED_REACH)
            .find(|ped| {
                let weapon = ped.ped().map_or(0, |detail| detail.weapon);
                weapon != 0 && self.ammo_of(player, weapon) == Some(ammo)
            })
            .map(|ped| ped.id);
        let fallen = fallen.and_then(|id| self.entities.get_mut(id));
        fallen.is_some_and(|ped| !std::mem::replace(&mut ped.life.looted, true))
    }

    /// The resources answered `gain`: kept when one agreed, else taken back.
    pub(crate) fn settle_gain(&mut self, gain: Gain, agreed: bool, now: Instant) -> Decisions {
        let mut decisions = Decisions::default();
        let Some(seat) = self.seats.get_mut(&gain.player) else {
            return decisions;
        };
        if agreed {
            let numbers = (gain.old, gain.old + gain.rounds);
            let told = ammo::changed(gain.player, gain.ammo, numbers, Cause::Gain);
            decisions.resources.extend(told);
        } else {
            // By as many as were given: the shots since took theirs from what is left.
            seat.pouch.change(gain.ammo, -i64::from(gain.rounds), now);
            let back = ammo::by_type(gain.ammo, -i64::from(gain.rounds));
            decisions.order([gain.player], &back);
        }
        self.keep_pouch(gain.player, now, true, &mut decisions);
        decisions
    }

    /// `player`'s rounds go to the database when they changed: at once, or once in a while as
    /// they fire.
    pub(crate) fn keep_pouch(
        &mut self,
        player: PlayerId,
        now: Instant,
        at_once: bool,
        decisions: &mut Decisions,
    ) {
        let Some(seat) = self.seats.get_mut(&player) else {
            return;
        };
        let pouch = &mut seat.pouch;
        pouch.settle_all(now);
        let due = pouch
            .kept_at
            .is_none_or(|at| now.saturating_duration_since(at) >= KEEP_EVERY);
        if !pouch.changed || !pouch.opened || !(at_once || due) {
            return;
        }
        (pouch.changed, pouch.kept_at) = (false, Some(now));
        if let Some(account) = &seat.account {
            decisions.pouches.push((account.clone(), seat.pouch.all()));
        }
    }
}
