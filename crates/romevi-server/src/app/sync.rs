// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's sync, answered with its view. The world takes the sync (`crate::world::sync`); this
//! is what cannot be pure: the sync read with the player's viewer, the view made under the
//! viewer's own lock after the world's is let go (so views are made side by side), and the
//! load's account. A sync takes the world's lock once: its datagram's number, the launcher
//! lease, the lobby's expiry and the sync itself are all looked at in that one lock.
use crate::app::{Hub, Lobby, Requester};
use crate::net::traffic::Lane;
use crate::world::{Moment, sync::Synced, views::Viewer};
use romevi_session::{Error, PlayerId, state::Sync};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

/// A sync that came as a datagram: its number and when it came, taken by the seat's
/// `crate::net::datagrams::Peer` in the sync's own lock.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Arrival {
    pub(crate) sequence: u32,
    pub(crate) at: Instant,
}

/// A sync's answer: the view, and the other players it shows with how far each is from the
/// viewer, in metres (what the body poses passed with it are ranked by).
pub(crate) struct Answered {
    pub(crate) view: Vec<u8>,
    pub(crate) nearby: Vec<(PlayerId, f32)>,
}

/// What a sync leaves when the world's lock is let go.
struct Taken {
    /// The sync as the viewer read it.
    sync: Sync,
    /// The player's viewer, which makes the view under its own lock.
    viewer: Arc<Mutex<Viewer>>,
    /// What the world made of it.
    synced: Synced,
    /// Fire and burns near the player are looked at in the same turn, when there are any.
    fires: bool,
    /// The sample as the anti-cheat is told it, when one listens.
    sample: Option<crate::guard::samples::Sample>,
}

impl Hub {
    /// The server's clock, in milliseconds since it started (wrapping): what views carry.
    pub(crate) fn clock(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /// A game's sync (its player's state, as bytes), not over a datagram: for the tests.
    #[cfg(test)]
    pub(crate) fn sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        self.sync_arrived(member, bytes, None)
            .map(|answered| answered.view)
    }

    /// A game's sync (its player's state, as bytes, which came as `arrival`): checked and kept,
    /// and answered with the view of the players near it.
    pub(crate) fn sync_arrived(
        &self,
        member: &Requester,
        bytes: &[u8],
        arrival: Option<Arrival>,
    ) -> Result<Answered, Error> {
        let started = Instant::now();
        let answer = self.answer_sync(member, bytes, arrival);
        let sent = answer.as_ref().map_or(0, |answered| answered.view.len());
        self.load.count(started, bytes.len(), sent);
        answer
    }

    /// [`Hub::sync_arrived`]'s work: the sync read and taken under the world's lock, the view
    /// made after it under the viewer's own lock, and what happened told last.
    pub(crate) fn answer_sync(
        &self,
        member: &Requester,
        bytes: &[u8],
        arrival: Option<Arrival>,
    ) -> Result<Answered, Error> {
        let id = member.id;
        let moment = self.moment();
        let (since, taken) = self.world(|lobby| {
            let since = Instant::now();
            (
                since,
                self.take_locked(lobby, member, (bytes, arrival), moment),
            )
        });
        let Taken {
            sync,
            viewer,
            synced,
            fires,
            sample,
        } = taken?;
        self.load.held(since);
        let mut parts = synced.view;
        let sight = self.sight_settings();
        let (view, nearby, listed) = {
            let mut viewer = viewer.lock().unwrap_or_else(|e| e.into_inner());
            let view = parts.view(&mut viewer, &sight, sync.ack);
            self.count_view(&viewer, &view, &parts.held);
            // Body poses go only with the players this view shows: one it leaves out is not
            // passed on, whatever its distance.
            let nearby =
                crate::world::body_poses::distances(parts.at, &parts.others, viewer.shown());
            (view, nearby, viewer.listed())
        };
        // The looks of what came into the view, after the viewer's lock is let go.
        self.scope_view(id, listed);
        self.tell_spared(id, parts.spared);
        self.observe_sample(id, sample, &sync.reports, &nearby);
        self.dispatch(synced.decisions);
        if let Some(death) = synced.death {
            let decisions = self.world(|world| world.reported_death(id, death));
            self.dispatch(decisions);
        }
        if fires {
            let moment = self.moment();
            let decisions = self.world(|world| world.exposure(id, moment));
            self.dispatch(decisions);
        }
        Ok(Answered { view, nearby })
    }

    /// The bytes of a view `viewer` made, by lane, and the still players it showed as before.
    fn count_view(&self, viewer: &Viewer, view: &[u8], held: &[PlayerId]) {
        let players = viewer.players_bytes().min(view.len());
        self.traffic.sent(Lane::Players, players);
        self.traffic.sent(Lane::Entities, view.len() - players);
        let shown = viewer.shown();
        self.traffic
            .held(held.iter().filter(|id| shown.contains(id)).count());
    }

    /// A sync's part under the world's lock: the datagram's number taken (when it came as one)
    /// and the launcher lease looked at, the lobby expired, the sync read with the player's
    /// viewer and taken by the world.
    fn take_locked(
        &self,
        lobby: &mut Lobby,
        member: &Requester,
        (bytes, arrival): (&[u8], Option<Arrival>),
        moment: Moment,
    ) -> Result<Taken, Error> {
        let id = member.id;
        match arrival {
            Some(arrival) => {
                let seat = lobby
                    .seats
                    .get_mut(&id)
                    .filter(|seat| seat.held_by(member))
                    .ok_or(Error::Key)?;
                if self.requires_launcher() && !self.lease_live(seat) {
                    return Err(Error::Launcher);
                }
                seat.link.datagram.take(arrival.sequence, arrival.at)?;
            }
            None if self.requires_launcher()
                && !lobby
                    .seats
                    .get(&id)
                    .is_some_and(|seat| self.lease_live(seat)) =>
            {
                return Err(Error::Launcher);
            }
            None => {}
        }
        self.expire_lobby(lobby);
        let seat = lobby
            .seats
            .get_mut(&id)
            .filter(|seat| seat.held_by(member))
            .ok_or(Error::Key)?;
        let sync = seat
            .link
            .viewer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(bytes)?;
        let viewer = Arc::clone(&seat.link.viewer);
        let mut synced =
            lobby.take_sync(id, &sync, moment, self.sync_rules(), || self.lifetimes())?;
        let events = lobby.event_round(|| self.event_settings(), moment);
        synced.decisions.extend(events);
        Ok(Taken {
            sample: self.sample_of(lobby, id, &sync, moment.now),
            sync,
            viewer,
            synced,
            fires: !lobby.blasts.quiet(),
        })
    }
}
