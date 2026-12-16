// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's sync, answered with its view. The world takes the sync (`crate::world::sync`); this
//! is what cannot be pure: the sync read with the player's viewer, the view made under the
//! viewer's own lock after the world's is let go (so views are made side by side), and the
//! load's account.
use crate::app::{Hub, Requester};
use romevi_session::Error;
use std::{sync::Arc, time::Instant};

impl Hub {
    /// The server's clock, in milliseconds since it started (wrapping): what views carry.
    pub(crate) fn clock(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /// A game's sync (its player's state, as bytes): checked and kept, and answered with the
    /// view of the players near it.
    pub(crate) fn sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let started = Instant::now();
        let answer = self.answer_sync(member, bytes);
        self.load
            .count(started, bytes.len(), answer.as_ref().map_or(0, Vec::len));
        answer
    }

    /// [`Hub::sync`]'s work: the sync read and taken under the world's lock, the view made
    /// after it under the viewer's own lock, and what happened told last.
    pub(crate) fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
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
        let moment = self.moment();
        let mut guard = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let since = Instant::now();
        self.expire_lobby(&mut guard);
        let lobby = &mut *guard;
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
        let synced = lobby.take_sync(id, &sync, moment, || self.lifetimes())?;
        // Fire and burns near the player are looked at in the same turn, when there are any.
        let fires = !lobby.blasts.quiet();
        drop(guard);
        self.load.held(since);
        let parts = synced.view;
        let view = viewer.lock().unwrap_or_else(|e| e.into_inner()).view_of(
            parts.at,
            (&parts.others, &parts.candidates),
            parts.header,
            sync.ack,
        );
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
        Ok(view)
    }
}
