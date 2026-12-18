// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `RESUME`: a seat taken back on a new connection.
use crate::{
    app::{Hub, Lobby, SeatLink},
    identity::token::{self, key_matches},
    net::control::Member,
    world::roster::Handover,
};
use romevi_quic::Close;
use romevi_session::{Error, PlayerId, VERSION};
use std::time::Instant;

/// The token a `RESUME <version> <token>` frame carries, once the frame is well formed.
pub(crate) fn resume_token(frame: &str) -> Result<&str, Error> {
    let words: Vec<&str> = frame.split_whitespace().collect();
    match words.as_slice() {
        ["RESUME", ours, given] if *ours == VERSION => token::validate(given).map(|()| *given),
        ["RESUME", ours, ..] if *ours == VERSION => Err(Error::BadFrame),
        ["RESUME", ..] => Err(Error::Version),
        _ => Err(Error::BadFrame),
    }
}

/// The seat whose token is `presented`. Every seat's token is compared, each in constant time,
/// and nothing stops at a match: the time taken tells nobody which seat it was, or whether any.
pub(crate) fn seat_by_token(lobby: &Lobby, presented: &str) -> Option<PlayerId> {
    lobby.seats.iter().fold(None, |hit, (id, seat)| {
        let same = key_matches(&seat.link.token, presented);
        hit.or(same.then_some(*id))
    })
}

impl Hub {
    /// `RESUME <version> <token>`: the seat the token names, taken back on a new connection.
    /// The player id stays; the token is replaced.
    pub(crate) fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let presented = resume_token(frame)?;
        let (handover, renewed) = {
            let mut guard = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            self.expire_lobby(&mut guard);
            let lobby = &mut *guard;
            let id = seat_by_token(lobby, presented).ok_or(Error::Key)?;
            let lease_ok = lobby
                .seats
                .get(&id)
                .is_some_and(|seat| !self.requires_launcher() || self.lease_live(seat));
            if !lease_ok {
                return Err(Error::Launcher);
            }
            let renewed = token::issue();
            let to = lobby.connect();
            let from = lobby.seats.get_mut(&id).map_or(0, |seat| {
                let mut link = SeatLink::new(renewed.clone(), seat.link.launcher.take());
                // What resources set for this player stays theirs on the new connection.
                link.game_systems = std::mem::take(&mut seat.link.game_systems);
                seat.restart(link, to, Instant::now())
            });
            let handover = Handover { id, from, to };
            lobby.retake(&handover);
            (handover, renewed)
        };
        // The connection that still held it (if any) is let go once the lobby is free again.
        if handover.from != 0 {
            self.hang_up(handover.from, Close::Replaced);
        }
        let member = Member {
            shared: self,
            id: handover.id,
            connection: handover.to,
        };
        Ok((member, renewed))
    }
}
