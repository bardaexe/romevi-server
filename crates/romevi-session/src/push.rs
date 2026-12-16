// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The push stream: what the server sends a player on its own (resource events, packets for
//! its pages and its natives), as soon as the server has it, on a stream of its own beside the
//! request/answer one, on the same connection. Nothing is polled for.
use crate::{Duplex, Error, Wire, packet, parse_field, resource};
use std::time::Duration;

/// How often the server checks that the seat a push stream serves is still held by its
/// connection, when it has had nothing to send. (Whether the game is still there is the
/// transport's to say: the connection's keep-alive and idle timeout.)
pub const SEAT_CHECK_EVERY: Duration = Duration::from_secs(2);
/// The most events one `EVENTS` frame carries (the frame's size bounds them too).
pub const MAX_EVENTS: usize = 64;

/// What came over the push stream.
#[derive(Debug)]
pub enum Pushed {
    /// Resource events for this player, oldest first.
    Events(Vec<resource::Event>),
    /// Packets for this player's game, oldest first.
    Packets(Vec<packet::ToClient>),
    /// The stream ended, and why; nothing comes after this.
    Closed(Error),
}

/// One frame of the stream, waited for as long as it takes.
pub fn read<S: Duplex>(wire: &mut Wire<S>) -> Result<Pushed, Error> {
    let frame = wire.read_next()?;
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("EVENTS") => {
            let events = fields
                .map(resource::Event::parse)
                .collect::<Result<Vec<_>, _>>()?;
            if events.is_empty() || events.len() > MAX_EVENTS {
                return Err(Error::BadFrame);
            }
            Ok(Pushed::Events(events))
        }
        Some("DATA") => {
            let length: usize = parse_field(fields.next())?;
            if fields.next().is_some() || length == 0 || length > packet::MAX_PACKET {
                return Err(Error::BadFrame);
            }
            let bytes = wire.read_bytes(length)?;
            let packets = packet::lines(&bytes)
                .map(packet::ToClient::decode)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Pushed::Packets(packets))
        }
        Some("ERROR") => Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
        _ => Err(Error::BadFrame),
    }
}
