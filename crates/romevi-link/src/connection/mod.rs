// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Taking a seat (`JOIN`, its answer and the hold before it in `held.rs`), taking it back
//! (`RESUME`), and the connection that holds it.

mod body_poses;
mod exchange;
mod held;
mod requests;
mod resources;
mod sync;
mod voice;

pub use held::Joining;
pub use voice::VoiceLane;
#[cfg(test)]
pub(crate) use voice::{MAX_OTHERS, lane_over};

use crate::connect::control;
use crate::{Stream, error::transport, punch::Punch};
pub(crate) use held::answered;
use romevi_quic::Trust;
use romevi_session::{
    CONNECT_TIMEOUT, Deltas, Error, Held, PLAYER_ROLE, PlayerId, VERSION, Wire, body_pose,
    check_lease, datagram, key_word, parse_joined, validate_key, validate_name, validate_ticket,
};
use std::{net::SocketAddr, sync::Arc, time::Instant};

/// A game's seat on one server: the QUIC connection, its control stream, the datagram lane of
/// players' state and what the deltas of that state build on.
pub struct Connection {
    pub(crate) quic: romevi_quic::Connection,
    /// The control stream: requests and their answers, one at a time.
    pub(super) control: exchange::Exchange<Stream>,
    /// The `MOTION` lane of the connection's datagrams.
    pub(super) lane: datagram::Lane,
    /// The `VOICE` lane, shared with the voice worker.
    pub(super) voice: std::sync::Arc<voice::Shared>,
    /// The `BODY_POSE` lane: the other players' newest body poses, kept until taken.
    pub(super) body_poses: body_pose::lane::Inbox,
    /// The number of this game's last body pose sent (0: none yet).
    pub(super) body_pose_sequence: u32,
    pub(super) deltas: Deltas,
    /// Views that came and could not be read, since the connection was made.
    pub(super) unread_views: u64,
    /// The seat's number, as the server gave it.
    pub player_id: PlayerId,
    pub(super) address: SocketAddr,
    /// How the server was trusted, so that [`Connection::resume`] trusts the same key again.
    pub(super) trust: Trust,
    /// What takes the seat back after the connection is lost. Secret: it goes only to this
    /// server, in `RESUME`, and is never logged or shown.
    pub(super) token: String,
    /// How the server is reached through its router, when it was: [`Connection::resume`]
    /// punches again.
    pub(super) punch: Option<Arc<Punch>>,
}

impl Connection {
    /// Join a server on this PC (a test, or a tool beside the server), with no ticket.
    pub fn join(address: SocketAddr, name: &str, key: &str) -> Result<Self, Error> {
        Self::join_as(address, name, key, None)
    }

    /// Join a server on this PC with an optional sign-in ticket. The server's key is taken as it
    /// comes ([`Trust::Loopback`], which the transport allows on loopback addresses only).
    pub fn join_as(
        address: SocketAddr,
        name: &str,
        key: &str,
        ticket: Option<&str>,
    ) -> Result<Self, Error> {
        Self::join_with_launcher(address, Trust::Loopback, name, key, ticket, None)
    }

    /// Join the server at `address`, trusted as `trust` says, as `name` with the guest `key`,
    /// an optional sign-in `ticket` and an optional launcher lease (`l1.` and 64 hex digits).
    /// Everything is checked before anything is connected.
    pub fn join_with_launcher(
        address: SocketAddr,
        trust: Trust,
        name: &str,
        key: &str,
        ticket: Option<&str>,
        launcher: Option<&str>,
    ) -> Result<Self, Error> {
        let seat = Joining {
            address,
            trust,
            name,
            key,
        };
        Self::join_through(seat, ticket, launcher, None, &mut |_| {})
    }

    /// [`Connection::join_with_launcher`], through the server's router when a `punch` is given
    /// ([`crate::punch`]; a later [`Connection::resume`] punches again). While a resource holds
    /// the join, the server's `HELD` lines are handed to `on_held` as they come.
    pub fn join_through(
        seat: Joining<'_>,
        ticket: Option<&str>,
        launcher: Option<&str>,
        punch: Option<Arc<Punch>>,
        on_held: &mut dyn FnMut(&Held),
    ) -> Result<Self, Error> {
        let Joining {
            address,
            trust,
            name,
            key,
        } = seat;
        validate_name(name)?;
        validate_key(key)?;
        if let Some(ticket) = ticket {
            validate_ticket(ticket)?;
        }
        if let Some(lease) = launcher {
            check_lease(lease)?;
        }
        let (quic, mut wire) = control(address, trust, punch.as_deref())?;
        let mut request = format!("JOIN {VERSION} {PLAYER_ROLE} {name} {}", key_word(key));
        // The server tells a lease from a ticket by its `l1.` prefix.
        for extra in [ticket, launcher].into_iter().flatten() {
            request.push(' ');
            request.push_str(extra);
        }
        let (player_id, token) = answered(&mut wire, &request, on_held)?;
        let mut seated = Self::seated(quic, wire, player_id, address, trust, token);
        seated.punch = punch;
        Ok(seated)
    }

    /// A connection that just took its seat.
    fn seated(
        quic: romevi_quic::Connection,
        wire: Wire<Stream>,
        player_id: PlayerId,
        address: SocketAddr,
        trust: Trust,
        token: String,
    ) -> Self {
        let shared = std::sync::Arc::new(voice::Shared::default());
        shared.connected(&quic);
        Self {
            quic,
            control: exchange::Exchange::over(wire),
            lane: datagram::Lane::new(Instant::now()),
            voice: shared,
            body_poses: body_pose::lane::Inbox::default(),
            body_pose_sequence: 0,
            deltas: Deltas::default(),
            unread_views: 0,
            player_id,
            address,
            trust,
            token,
            punch: None,
        }
    }

    /// Take the same seat back on a new connection after this one was lost. The server keeps a
    /// dropped seat for [`RECONNECT_WINDOW`]; after that this fails and the game joins again.
    /// On failure the connection is left as it was. Streams of the old connection (push,
    /// files) are their owners' to open again.
    ///
    /// [`RECONNECT_WINDOW`]: romevi_session::RECONNECT_WINDOW
    pub fn resume(&mut self) -> Result<(), Error> {
        let (quic, wire) = control(self.address, self.trust, self.punch.as_deref())?;
        let (control, answer) = exchange::Exchange::resuming(wire, &self.token)?;
        let (player_id, token) = parse_joined(&answer)?;
        if player_id != self.player_id {
            return Err(Error::BadFrame);
        }
        // Every resume gives a new token; the old one is spent.
        self.voice.connected(&quic);
        self.quic = quic;
        self.control = control;
        self.token = token;
        self.lane = datagram::Lane::new(Instant::now());
        self.body_poses.clear();
        self.deltas.clear();
        Ok(())
    }

    /// Join on a QUIC connection the caller made (a tool's own endpoint, a test's lossy link),
    /// with no ticket and no lease. A later [`Connection::resume`] trusts the key this
    /// connection proved.
    pub fn join_over(quic: romevi_quic::Connection, name: &str, key: &str) -> Result<Self, Error> {
        validate_name(name)?;
        validate_key(key)?;
        let address = quic.remote_address().ok_or(Error::Identity)?;
        let trust = quic.server_key().map_or(Trust::Loopback, Trust::Key);
        let stream = quic
            .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
            .map_err(transport)?;
        let mut wire = Wire::over(Stream::from(stream))?;
        let request = format!("JOIN {VERSION} {PLAYER_ROLE} {name} {}", key_word(key));
        let (player_id, token) = answered(&mut wire, &request, &mut |_| {})?;
        Ok(Self::seated(quic, wire, player_id, address, trust, token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_lease_is_refused_before_connecting() {
        // Nothing listens there: a connection attempt would fail with `Io`.
        let nowhere: SocketAddr = "127.0.0.1:9".parse().unwrap();
        for lease in [
            format!("l1.{}", "a".repeat(63)),
            format!("l1.{}", "g".repeat(64)),
            format!("l2.{}", "a".repeat(64)),
            format!("l1.{}", "a".repeat(65)),
        ] {
            let joined = Connection::join_with_launcher(
                nowhere,
                Trust::Loopback,
                "ana",
                "",
                None,
                Some(&lease),
            );
            assert!(matches!(joined, Err(Error::Launcher)), "{lease}");
        }
        let bad_name = Connection::join_with_launcher(nowhere, Trust::Loopback, "", "", None, None);
        assert!(matches!(bad_name, Err(Error::Name)));
        let bad_ticket =
            Connection::join_with_launcher(nowhere, Trust::Loopback, "ana", "", Some("a-b"), None);
        assert!(matches!(bad_ticket, Err(Error::Ticket)));
        assert!(check_lease(&format!("l1.{}", "aB3".repeat(21) + "f")).is_ok());
    }
}
