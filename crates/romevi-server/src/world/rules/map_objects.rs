// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's broken and looted objects (`crate::world::objects::map` holds them): a game's
//! report, a resource's word, the reset timer, and the games told as they come near.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_session::map_object::MapObject;
use romevi_session::order::{MapObjects, Order};
use romevi_session::{Error, PlayerId};

use crate::world::decisions::Decisions;
use crate::world::objects::map::{Change, REPORT_REACH, TELL_RADIUS, distance};
use crate::world::roster::Requester;
use crate::world::{Moment, World};

impl<L> World<L> {
    /// `map.object` from `member`'s game: an object near its player turned broken or looted.
    /// Taken when the player is in the world, the report is well formed and names a state,
    /// it is within [`REPORT_REACH`] of the player and inside the game's allowance; its bits
    /// are added to what is held, and the reporter is answered with what is held now (after
    /// every order decided before its report, so its game knows those were older and never takes
    /// back what its player just did for them). Anything else is let go without an answer.
    pub(crate) fn map_object_reported(
        &mut self,
        member: &Requester,
        report: MapObject,
        moment: Moment,
    ) -> Result<Decisions, Error> {
        if !report.valid() || report.state == 0 {
            return Err(Error::BadFrame);
        }
        let Ok(Some(at)) = self.member_at(member.id, member.connection, moment.requires_spawn)
        else {
            return Ok(Decisions::default());
        };
        if distance(at, report.position) > REPORT_REACH
            || !self.map_objects.allow(member.id, moment.now)
        {
            return Ok(Decisions::default());
        }
        let bucket = self.entities.bucket_of(member.id);
        let (change, dropped) =
            self.map_objects
                .put((bucket, report), true, Some(member.id), moment.now);
        let mut decisions = Decisions::default();
        let answer = self
            .map_objects
            .held_as(bucket, report.model, report.position);
        decisions.order(
            [member.id],
            &Order::MapObjects(MapObjects {
                objects: vec![answer],
            }),
        );
        if let Some(key) = self.map_objects.find(bucket, report.model, report.position) {
            self.map_objects.mark_told(member.id, bucket, key);
        }
        if let Some(change) = change {
            self.tell(change, &mut decisions);
        }
        if let Some(dropped) = dropped {
            self.tell(dropped, &mut decisions);
        }
        Ok(decisions)
    }

    /// `World.SetMapObject`: the server's word on the object of `object.model` at
    /// `object.position` in `bucket`; state 0 puts it back.
    pub(crate) fn set_map_object(
        &mut self,
        bucket: u32,
        object: MapObject,
        now: Instant,
    ) -> Decisions {
        let (change, dropped) = self.map_objects.put((bucket, object), false, None, now);
        let mut decisions = Decisions::default();
        for change in change.into_iter().chain(dropped) {
            self.tell(change, &mut decisions);
        }
        decisions
    }

    /// `World.ResetMapObjects`: put back every held object of `bucket` within the area (all of
    /// the bucket without one). How many, and what that decided.
    pub(crate) fn reset_map_objects(
        &mut self,
        bucket: u32,
        area: Option<([f32; 3], f32)>,
    ) -> (usize, Decisions) {
        let changes = self.map_objects.reset(bucket, area);
        let mut decisions = Decisions::default();
        let count = changes.len();
        for change in changes {
            self.tell(change, &mut decisions);
        }
        (count, decisions)
    }

    /// `World.GetMapObjects`: the held objects of `bucket` within `radius` of `centre`, nearest
    /// first.
    pub(crate) fn map_objects_within(
        &self,
        bucket: u32,
        centre: [f32; 3],
        radius: f32,
    ) -> Vec<MapObject> {
        self.map_objects.within(bucket, centre, radius)
    }

    /// Once [`crate::world::objects::map::NEAR_EVERY`]: held objects older than the owner's
    /// `map_object_reset_seconds` (`reset`; none: never) are put back, players who left are
    /// forgotten, and every player in the world is told of the held objects they came near.
    pub(crate) fn maintain_map_objects(
        &mut self,
        reset: Option<Duration>,
        moment: Moment,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        if !self.map_objects.due(moment.now) {
            return decisions;
        }
        if let Some(after) = reset {
            for change in self.map_objects.expire(after, moment.now) {
                self.tell(change, &mut decisions);
            }
        }
        let present: BTreeSet<PlayerId> = self.players.keys().copied().collect();
        self.map_objects.keep_players(&present);
        for player in present {
            if !self.in_world(player, moment.requires_spawn) {
                continue;
            }
            let Some(at) = self.pose(player).map(|pose| pose.position()) else {
                continue;
            };
            let bucket = self.entities.bucket_of(player);
            let objects = self.map_objects.near(player, bucket, at);
            if !objects.is_empty() {
                decisions.order([player], &Order::MapObjects(MapObjects { objects }));
            }
        }
        decisions
    }

    /// Tell `change`: an object put back to every player told of it; one held to every player of
    /// its bucket within [`TELL_RADIUS`] or told of it before, but the one who reported it (each marked told). The
    /// resources hear it too.
    fn tell(&mut self, change: Change, decisions: &mut Decisions) {
        let order = Order::MapObjects(MapObjects {
            objects: vec![change.object],
        });
        if change.object.state == 0 {
            let told = self.map_objects.untell(&change.key);
            decisions.order(told, &order);
        } else {
            let bucket = change.key.0;
            let near: Vec<PlayerId> = self
                .players
                .keys()
                .copied()
                .filter(|player| Some(*player) != change.by)
                .filter(|player| self.entities.bucket_of(*player) == bucket)
                .filter(|player| {
                    self.map_objects.was_told(*player, &change.key)
                        || self.pose(*player).is_some_and(|pose| {
                            distance(pose.position(), change.object.position) <= TELL_RADIUS
                        })
                })
                .collect();
            for player in &near {
                self.map_objects.mark_told(*player, bucket, change.key);
            }
            decisions.order(near, &order);
        }
        decisions.resources.extend(change.event());
    }
}

#[cfg(test)]
#[path = "map_tests.rs"]
mod tests;
