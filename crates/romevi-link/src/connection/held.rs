// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A join's answer: the `HELD` lines while a resource of the server holds the join, then the
//! seat or the refusal.
use super::Connection;
use romevi_quic::Trust;
use romevi_session::{Answer, Error, Held, PlayerId, Wire, parse_answer};
use std::net::SocketAddr;

impl Connection {
    /// [`Connection::join`], hearing each `HELD` line while a resource holds the join: a test's
    /// or a tool's way to read what a held player is shown.
    pub fn join_held(
        address: SocketAddr,
        name: &str,
        key: &str,
        on_held: &mut dyn FnMut(&Held),
    ) -> Result<Self, Error> {
        let seat = Joining {
            address,
            trust: Trust::Loopback,
            name,
            key,
        };
        Self::join_through(seat, None, None, None, on_held)
    }
}

/// Where and as whom a game joins: the server's address and how it is trusted, the player's
/// name and the server's guest key.
#[derive(Clone, Copy, Debug)]
pub struct Joining<'a> {
    pub address: SocketAddr,
    pub trust: Trust,
    pub name: &'a str,
    pub key: &'a str,
}

/// Send `JOIN` and read the server's answer: `HELD` lines (each handed to `on_held`; after the
/// first, the next line is waited for as long as the connection lives, the server writing one
/// every [`romevi_session::HELD_EVERY`]), then `JOINED` or `ERROR`.
pub(crate) fn answered<S: romevi_session::Duplex>(
    wire: &mut Wire<S>,
    request: &str,
    on_held: &mut dyn FnMut(&Held),
) -> Result<(PlayerId, String), Error> {
    wire.write(request)?;
    let mut line = wire.read()?;
    loop {
        match parse_answer(&line)? {
            Answer::Joined(id, token) => return Ok((id, token)),
            Answer::Held(held) => on_held(&held),
        }
        line = wire.read_next()?;
    }
}
