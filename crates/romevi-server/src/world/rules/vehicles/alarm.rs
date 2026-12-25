// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car alarms (protocol 45): whether a vehicle's alarm sounds is kept in its detail, which the
//! views carry to every game near; each game sounds its copy's alarm while it is on.
//!
//! An alarm starts by a resource's word (`vehicle:SetAlarm`) or when a game says one went off on
//! its copy (`vehicle.alarm` on): taken from the game that simulates the car, whose player sits
//! in it, or whose player stands within [`ALARM_CLAIM_RANGE`] of it in the same routing bucket.
//! Never on a wreck. It ends by a resource's word, when the simulating game says its own alarm
//! ran out (`vehicle.alarm` off, taken from that game only), when the car is wrecked or gone, or
//! `ALARM_LONGEST` (`world::vehicles::alarms`) after it started. Each change is told to the
//! resources (`romevi:vehicleAlarmChanged`). None raises the vehicle's generation.
use std::time::Instant;

use romevi_session::Error;
use romevi_session::entity::EntityId;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Refusal};
use crate::world::roster::Requester;
use crate::world::vehicles::alarms::ALARM_CLAIM_RANGE;
use crate::world::vehicles::{ALARM_CHANGED, event};

/// Why an alarm changed, as the resources hear it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    /// A player's game said it went off or ran out.
    Game,
    /// A resource set it.
    Resource,
    /// It sounded for `ALARM_LONGEST`.
    Timeout,
    /// The car is a wreck.
    Destroyed,
}

impl Reason {
    fn word(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Resource => "resource",
            Self::Timeout => "timeout",
            Self::Destroyed => "destroyed",
        }
    }
}

impl<L> World<L> {
    /// Whether vehicle `id`'s alarm sounds; none for an entity that is not a vehicle, or not there.
    pub(crate) fn alarm_of(&self, id: EntityId) -> Option<bool> {
        self.vehicle_state(id).map(|vehicle| vehicle.alarm)
    }

    /// `vehicle:SetAlarm`: start or end vehicle `id`'s alarm in every game. A wreck's does not
    /// start ([`Refusal::Destroyed`]); no change is no event.
    pub(crate) fn set_alarm(
        &mut self,
        id: EntityId,
        on: bool,
        now: Instant,
    ) -> Result<Decisions, Refusal> {
        self.vehicle_state(id).ok_or(Refusal::Unknown)?;
        if on && self.entities.get(id).is_some_and(|entity| entity.dead()) {
            return Err(Refusal::Destroyed);
        }
        self.put_alarm(id, on, now, (Reason::Resource, 0))
    }

    /// `vehicle.alarm`: `member`'s game says shared vehicle `entity`'s alarm went off (`on`) or,
    /// simulating it, ran out. Anything not taken is let go without an answer.
    pub(crate) fn said_alarm(
        &mut self,
        member: &Requester,
        (entity, on): (u32, bool),
        now: Instant,
    ) -> Result<Decisions, Error> {
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        let Some(id) = EntityId::new(u64::from(entity)).filter(|id| self.alarm_of(*id).is_some())
        else {
            return Ok(Decisions::default());
        };
        let taken = if on {
            self.may_start_alarm(member, id)
        } else {
            self.simulated_by(member, entity).is_some()
        };
        if !taken {
            return Ok(Decisions::default());
        }
        let source = (Reason::Game, member.id.get());
        Ok(self.put_alarm(id, on, now, source).unwrap_or_default())
    }

    /// Whether `member`'s game may say vehicle `id`'s alarm went off: it simulates the car, its
    /// player sits in it, or stands within [`ALARM_CLAIM_RANGE`] of it in its routing bucket. Never
    /// of a wreck.
    fn may_start_alarm(&self, member: &Requester, id: EntityId) -> bool {
        let Some(vehicle) = self.entities.get(id).filter(|vehicle| !vehicle.dead()) else {
            return false;
        };
        if vehicle.simulator == Some(member.id) {
            return true;
        }
        if self
            .entities
            .seat_of(member.id)
            .is_some_and(|(seated, _)| seated == id)
        {
            return true;
        }
        let same_bucket = self.entities.bucket_of(member.id) == vehicle.bucket;
        let near = self.pose(member.id).is_some_and(|pose| {
            entities::distance(pose.position(), vehicle.position()) <= ALARM_CLAIM_RANGE
        });
        same_bucket && near
    }

    /// The alarms that sounded for `ALARM_LONGEST`, and those of wrecks, end; those of
    /// vehicles that are gone are forgotten. With the entities' upkeep.
    pub(crate) fn end_stale_alarms(&mut self, now: Instant) -> Decisions {
        let mut decisions = Decisions::default();
        if self.alarms.is_empty() {
            return decisions;
        }
        let stale = self.alarms.stale(now);
        for id in self.alarms.sounding() {
            let reason = match self.entities.get(id) {
                None => {
                    self.alarms.ended(id);
                    continue;
                }
                Some(vehicle) if vehicle.dead() => Reason::Destroyed,
                Some(_) if stale.contains(&id) => Reason::Timeout,
                Some(_) => continue,
            };
            decisions.extend(
                self.put_alarm(id, false, now, (reason, 0))
                    .unwrap_or_default(),
            );
        }
        decisions
    }

    /// Vehicle `id`'s alarm is `on` for every game from `now`, for `reason`, said by `player`'s
    /// game (0: no player's); the resources are told when it changed.
    fn put_alarm(
        &mut self,
        id: EntityId,
        on: bool,
        now: Instant,
        (reason, player): (Reason, u64),
    ) -> Result<Decisions, Refusal> {
        let was = self.alarm_of(id).ok_or(Refusal::Unknown)?;
        if on {
            self.alarms.started(id, now);
        } else {
            self.alarms.ended(id);
        }
        let mut decisions = Decisions::default();
        if was == on {
            return Ok(decisions);
        }
        self.edit_vehicle_state(id, |vehicle| vehicle.alarm = on)?;
        let body = json!({"vehicle": id.get(), "on": on, "reason": reason.word()});
        decisions
            .resources
            .extend(event(ALARM_CHANGED, body).map(|event| (player, event)));
        Ok(decisions)
    }
}
