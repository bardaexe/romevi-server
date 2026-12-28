// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's control stream: `JOIN` (perhaps held by the resources first) or `RESUME` first,
//! then its requests. The seat it holds is a
//! [`Member`] until the stream ends.
mod held;
mod join;
mod packets;
mod requests;
mod resume;

use crate::{
    app::Hub,
    net::connection::{Link, refusal},
    world::{decisions::Decisions, roster::GRACE},
};
use romevi_guard_api::facts::Stage;
use romevi_session::{Duplex, Error, PlayerId, Wire};
use std::{sync::atomic::Ordering, time::Instant};

/// A seat held by one control stream, from `JOIN` or `RESUME` until the stream ends: dropping it
/// lets the seat go (kept for [`GRACE`], or freed at once when its game said goodbye or its lease
/// is gone).
pub(crate) struct Member<'a> {
    pub(crate) shared: &'a Hub,
    pub(crate) id: PlayerId,
    /// The number of the connection holding the seat.
    pub(crate) connection: u64,
}

impl Drop for Member<'_> {
    fn drop(&mut self) {
        let shared = self.shared;
        let goodbye = shared.goodbye(self.connection);
        shared.unbind(self.connection);
        if let Some(departure) = goodbye {
            shared.removals.forget(self.connection);
            shared.free_left(self.id, self.connection, departure);
            return;
        }
        let mut lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
        shared.removals.forget(self.connection);
        let Some(seat) = lobby.seats.get(&self.id) else {
            return;
        };
        // Taken back on another connection: that one holds it now.
        if seat.connection != self.connection {
            return;
        }
        if shared.requires_launcher() && !shared.lease_live(seat) {
            info!(
                "player",
                "lost the connection to {} and their launcher: the seat is free",
                lobby.who(self.id)
            );
            lobby.remove(self.id);
            return;
        }
        if let Some(seat) = lobby.seats.get_mut(&self.id) {
            seat.left = Some(Instant::now());
            seat.connection = 0;
        }
        if let Some(player) = lobby.players.get_mut(&self.id) {
            player.motion = None;
        }
        lobby.file_player(self.id);
        lobby.roster_changed();
        let mut decisions = Decisions::default();
        lobby.keep_pouch(self.id, Instant::now(), true, &mut decisions);
        info!(
            "player",
            "lost the connection to {}: the seat is kept for {} s",
            lobby.who(self.id),
            GRACE.as_secs()
        );
        drop(lobby);
        shared.dispatch(decisions);
        shared.observe_seat(self.id, Stage::Lost);
    }
}

/// A key as a frame spells it: `-` stands for the empty key.
pub(crate) fn unspelled(field: &str) -> &str {
    match field {
        "-" => "",
        key => key,
    }
}

impl Hub {
    /// A game's control stream: `JOIN` or `RESUME` first, then its requests until it ends.
    pub(crate) fn serve_session<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        if link.control.swap(true, Ordering::AcqRel) {
            return wire.write("ERROR bad-frame");
        }
        let since = Instant::now();
        let (taken, stage) = if hello.split_whitespace().next() == Some("RESUME") {
            (self.resume(hello), Stage::Resumed)
        } else {
            (self.join_over(&mut wire, hello), Stage::Joined)
        };
        let (member, token) = match taken {
            Ok(taken) => taken,
            Err(error) => {
                self.join_failed(hello, &error, since);
                // The connection may try again.
                link.control.store(false, Ordering::Release);
                return wire.write(&refusal(&error));
            }
        };
        // Bound before the answer: the game may open its other streams as soon as it reads it.
        self.bind(link, member.id, member.connection);
        self.vouch_seat(link, member.id);
        self.observe_seat(member.id, stage);
        if let Some(quic) = &link.quic
            && let Some(relay) = quic.via()
        {
            let from = quic
                .remote_address()
                .map_or_else(String::new, |address| format!(" from {address}"));
            info!(
                "player",
                "player {} is in{from} via the relay at {relay}",
                member.id.get()
            );
        }
        wire.write(&format!("JOINED {} {token}", member.id.get()))?;
        // Whatever ends the requests, the member is dropped on the way out.
        self.serve_requests(&mut wire, &member)
    }
}
