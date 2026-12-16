// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state as QUIC datagrams: the `romevi-state` thread takes each datagram from the
//! endpoint, answers a game's sync ([`Shared::sync`]) and sends the view back in up to nine
//! parts. The connection is the seat (bound when `JOIN` or `RESUME` succeeded on it); TLS
//! authenticates every datagram and QUIC stops replays, so only the sequence is checked here.
use crate::{Requester, Shared};
use romevi_session::{
    Error,
    datagram::{self, Packet},
};
use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
/// The least time between two syncs of one seat.
const GAP: Duration = Duration::from_millis(50);
pub(super) struct Peer; // B-f §8.1 Peer
impl Default for Peer { fn default() -> Self { todo!("B-f §8.1 Peer::default") } }
#[cfg(test)]
mod tests;
pub(crate) fn start(shared: &Arc<Shared>) -> std::io::Result<()> { todo!("B-f §8.2 start") }
impl Shared { // B-f stub
    pub(crate) fn datagram_answer(&self, member: &Requester, bytes: &[u8], now: Instant) -> Result<Vec<Vec<u8>>, Error> { todo!("B-f §8.3 datagram_answer") }
} // B-f stub
