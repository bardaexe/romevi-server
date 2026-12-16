// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's sync, answered with its view (the hub's side; the pure part goes to `world::sync`).
use crate::{
    app::{Hub, Requester},
    world::{decisions::Decisions, entities, motion, views},
};
use romevi_session::{Error, Motion, PlayerId};
use std::{sync::Arc, time::Instant};

impl Hub {
    /// The server's clock, in milliseconds since it started (wrapping): what views carry.
    pub(crate) fn clock(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /// A game's sync (its player's state, as bytes): checked and kept, and answered with the
    /// view of the players near it. Only after the game reported the current world in free
    /// roam (and, on a server that spawns, after its spawn) is its state taken and others shown
    /// to it; a sample the motion checks refuse is not stored.
    pub(crate) fn sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let started = Instant::now();
        let answer = self.answer_sync(member, bytes);
        self.load
            .count(started, bytes.len(), answer.as_ref().map_or(0, Vec::len));
        answer
    }

    /// [`Hub::sync`]'s work: the sync read and judged under the lobby's lock, the view made
    /// after it under the viewer's own lock, and what happened told last.
    pub(crate) fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        use romevi_session::{Transform, action, entity::Kind};
        let id = member.id;
        if self.requires_launcher() {
            let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
            if !lobby
                .seats
                .get(&id)
                .is_some_and(|seat| self.lease_live(seat))
            {
                return Err(Error::Launcher);
            }
        }
        let (now, clock) = (Instant::now(), self.clock());
        let requires_spawn = self.requires_spawn();
        let mut guard = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let since = Instant::now();
        self.expire_lobby(&mut guard);
        let lobby = &mut *guard;
        let epoch = lobby.world_epoch;
        let seat = lobby
            .seats
            .get_mut(&id)
            .filter(|seat| seat.connection == member.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        let sync = seat
            .link
            .viewer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(bytes)?;
        seat.heard = Some(now);
        let in_world = seat.loaded == Some(epoch) && (!requires_spawn || seat.spawned);
        let current = sync.epoch == epoch;
        let transform = sync
            .sample
            .map(|sample| sample.unpack())
            .transpose()?
            .map(motion::sanitize);
        let motion = Motion {
            sequence: sync.sequence,
            transform,
        };
        let player = lobby.players.get_mut(&id).ok_or(Error::BadFrame)?;
        let newer = player.motion.is_none_or(|old| motion.is_newer_than(old));
        // The checker remembers what it accepts: it is asked only when all else holds.
        let accepted = newer && current && in_world && seat.motion.accept(transform, now);
        let mut happenings = Vec::new();
        let mut death = None;
        if accepted {
            player.motion = Some(motion);
            if let Some(pose) = transform {
                seat.model = pose.model();
                death = seat.standing.observe(pose, now, clock);
            }
            let in_vehicle = transform
                .is_some_and(|pose| pose.ride().is_some() || pose.action().has(action::IN_VEHICLE));
            if let Some((entity, seat)) = lobby.entities.observe(id, in_vehicle, now) {
                happenings.push(entities::Happening::Left {
                    player: id,
                    entity,
                    seat,
                });
            }
        }
        let seeing = in_world && current;
        if seeing {
            for report in &sync.reports {
                let was = lobby.entities.destroyed(report.id);
                if !lobby.entities.report(id, sync.sequence, report) {
                    continue;
                }
                lobby.entities.remember(report.id, clock);
                if was || !lobby.entities.destroyed(report.id) {
                    continue;
                }
                let Some(entity) = lobby.entities.get(report.id) else {
                    continue;
                };
                happenings.push(if entity.kind == Kind::Ped {
                    let (killer, weapon) = crate::world::peds::credited(&entity.life, now);
                    entities::Happening::Died {
                        entity: report.id,
                        killer,
                        weapon,
                    }
                } else {
                    entities::Happening::Destroyed { entity: report.id }
                });
            }
        }
        happenings.extend(lobby.maintain_entities(now, requires_spawn, || self.lifetimes()));

        let at = if seeing { lobby.pose(id) } else { None };
        let bucket = lobby.entities.routing.bucket_of(id);
        let others: Vec<(PlayerId, Option<Transform>)> = lobby
            .players
            .values()
            .filter(|other| other.id != id && lobby.entities.routing.bucket_of(other.id) == bucket)
            .map(|other| {
                let pose = other.motion.and_then(|motion| motion.transform);
                let shown = pose.map(|pose| match lobby.seats.get(&other.id) {
                    Some(seat) => seat.standing.apply(pose),
                    None => pose,
                });
                (other.id, shown)
            })
            .collect();
        let header = views::Header {
            time: clock,
            revision: lobby.revision,
            epoch,
        };
        let candidates = views::candidates(id, at, &lobby.entities);
        let viewer = Arc::clone(&lobby.seats.get(&id).ok_or(Error::Key)?.link.viewer);
        drop(guard);
        self.load.held(since);
        let view = viewer.lock().unwrap_or_else(|e| e.into_inner()).view_of(
            at,
            (&others, &candidates),
            header,
            sync.ack,
        );
        if !happenings.is_empty() {
            let mut decisions = Decisions::default();
            crate::world::rules::told(happenings, &mut decisions);
            self.dispatch(decisions);
        }
        if let Some(death) = death {
            self.dispatch(self.world(|world| world.reported_death(id, death)));
        }
        self.dispatch(self.world(|world| world.exposure(id, self.moment())));
        Ok(view)
    }
}
