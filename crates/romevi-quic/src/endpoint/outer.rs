// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relay's side of a tunnel: frames from the game server are opened and their packets
//! handed to a handler on the I/O thread (not queued); players' packets are sealed and sent to
//! the server. The relay follows the server when an authentic, newer frame comes from a new
//! address (its home address changed).

use std::{io, net::SocketAddr};

use crate::{
    link::{Packet, Received},
    tunnel::{self, Delivered, Frame, Keys, Kind, Window},
};

use super::state::State;
use super::{Endpoint, lock};

/// What the relay's side does with a packet the server sent to a player.
type Handler = Box<dyn FnMut(Delivered<'_>) + Send>;

/// The relay's side of its one tunnel.
pub(super) struct Outer {
    /// Where the server's frames come from now, and where frames to it go.
    server: SocketAddr,
    keys: Keys,
    /// The last counter sent (counters start at 1).
    sent: u64,
    window: Window,
    handler: Handler,
}

impl State {
    /// A frame that may be from the server.
    pub(super) fn outer_frame(&mut self, datagram: Received) {
        let source = datagram.source;
        let mut data = datagram.data;
        let tunnels = &mut self.tunnels;
        let Some(outer) = tunnels.outer.as_mut() else {
            return;
        };
        let Ok(opened) = tunnel::open(&outer.keys.to_players, &mut data) else {
            tunnels.counts.frames_refused += 1;
            return;
        };
        let moved = source != outer.server;
        if (moved && opened.counter <= outer.window.highest()) || !outer.window.take(opened.counter)
        {
            tunnels.counts.frames_refused += 1;
            return;
        }
        outer.server = source;
        let payload = &data[opened.payload.clone()];
        match (opened.kind, opened.player) {
            (Kind::Packet, Some(player)) => (outer.handler)(Delivered {
                player,
                verified: opened.verified,
                packet: payload,
            }),
            (Kind::Ping, _) => {
                outer.sent += 1;
                let pong = Frame {
                    kind: Kind::Pong,
                    verified: false,
                    player: None,
                    payload,
                };
                tunnel::seal(
                    &outer.keys.to_server,
                    outer.sent,
                    &pong,
                    &mut tunnels.sealed,
                );
                let packet = Packet {
                    destination: outer.server,
                    source: None,
                    ecn: None,
                    contents: &tunnels.sealed,
                    segment_size: None,
                };
                let _ = self.link.send(&packet);
            }
            _ => {}
        }
    }
}

impl Endpoint {
    /// Serves the relay's side of a tunnel to the game server at `server` (as this endpoint
    /// sees it): its frames' packets go to `handler`, on the I/O thread with the endpoint locked
    /// (so the handler must not call this endpoint). Replaces a tunnel served before.
    pub fn tunnel_serve(
        &self,
        server: SocketAddr,
        keys: Keys,
        handler: impl FnMut(Delivered<'_>) + Send + 'static,
    ) {
        lock(&self.shared().state).tunnels.outer = Some(Outer {
            server,
            keys,
            sent: 0,
            window: Window::new(),
            handler: Box::new(handler),
        });
    }

    /// Stops serving the tunnel: the server's frames are dropped from now on.
    pub fn tunnel_stop(&self) {
        lock(&self.shared().state).tunnels.outer = None;
    }

    /// Where the served tunnel's server is now (it follows the server's address).
    pub fn tunnel_server(&self) -> Option<SocketAddr> {
        let state = lock(&self.shared().state);
        state.tunnels.outer.as_ref().map(|outer| outer.server)
    }

    /// Seals a player's packet and sends it to the served tunnel's server.
    pub fn tunnel_send(&self, player: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let mut state = lock(&self.shared().state);
        let state = &mut *state;
        let tunnels = &mut state.tunnels;
        let outer = tunnels
            .outer
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no tunnel served"))?;
        outer.sent += 1;
        let frame = Frame {
            kind: Kind::Packet,
            verified: false,
            player: Some(player),
            payload: packet,
        };
        tunnel::seal(
            &outer.keys.to_server,
            outer.sent,
            &frame,
            &mut tunnels.sealed,
        );
        let datagram = Packet {
            destination: outer.server,
            source: None,
            ecn: None,
            contents: &tunnels.sealed,
            segment_size: None,
        };
        state.link.send(&datagram)
    }
}
