// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Taking a seat (`JOIN`), taking it back (`RESUME`), and the connection that holds it.

use super::requests::ask;
use super::sync::Deltas;
use crate::validate::{check_lease, check_token};
use crate::{
    CONNECT_TIMEOUT, Error, PLAYER_ROLE, PlayerId, Stream, VERSION, Wire, datagram,
    error::{closed, transport},
    key_word, parse_field, validate_key, validate_name, validate_ticket,
};
use romevi_quic::Trust;
use std::{net::SocketAddr, time::Instant};

/// A game's seat on one server: the QUIC connection, its control stream, the datagram lane of
/// players' state and what the deltas of that state build on.
pub struct Connection {
    pub(super) quic: romevi_quic::Connection,
    /// The control stream: requests and their answers, one at a time.
    pub(crate) wire: Wire<Stream>,
    /// The `MOTION` lane of the connection's datagrams.
    pub(super) lane: datagram::Lane,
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
}

/// A new QUIC connection to `address` (its own endpoint, a socket of the server's address
/// family), trusted as `trust` says.
pub fn connect(address: SocketAddr, trust: Trust) -> Result<romevi_quic::Connection, Error> {
    let endpoint = romevi_quic::Endpoint::client_for(address, romevi_quic::Config::game())
        .map_err(transport)?;
    endpoint.connect(address, trust).map_err(closed)
}

/// A connection and its control stream.
fn control(
    address: SocketAddr,
    trust: Trust,
) -> Result<(romevi_quic::Connection, Wire<Stream>), Error> {
    let quic = connect(address, trust)?;
    let stream = quic
        .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
        .map_err(transport)?;
    let wire = Wire::over(Stream::from(stream))?;
    Ok((quic, wire))
}

/// The server's answer to `JOIN` or `RESUME`: `JOINED <id> <token>`, or the `ERROR` that
/// refuses the seat.
fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        Some("JOINED") => {
            let id = PlayerId::new(parse_field(fields.next())?);
            let token = fields.next().ok_or(Error::BadFrame)?;
            check_token(token)?;
            if fields.next().is_some() {
                return Err(Error::BadFrame);
            }
            Ok((id, token.to_owned()))
        }
        _ => Err(Error::BadFrame),
    }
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
        validate_name(name)?;
        validate_key(key)?;
        if let Some(ticket) = ticket {
            validate_ticket(ticket)?;
        }
        if let Some(lease) = launcher {
            check_lease(lease)?;
        }
        let (quic, mut wire) = control(address, trust)?;
        let mut request = format!("JOIN {VERSION} {PLAYER_ROLE} {name} {}", key_word(key));
        // The server tells a lease from a ticket by its `l1.` prefix.
        for extra in [ticket, launcher].into_iter().flatten() {
            request.push(' ');
            request.push_str(extra);
        }
        let (player_id, token) = parse_joined(&ask(&mut wire, &request)?)?;
        Ok(Self::seated(quic, wire, player_id, address, trust, token))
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
        Self {
            quic,
            wire,
            lane: datagram::Lane::new(Instant::now()),
            deltas: Deltas::default(),
            unread_views: 0,
            player_id,
            address,
            trust,
            token,
        }
    }

    /// Take the same seat back on a new connection after this one was lost. The server keeps a
    /// dropped seat for [`RECONNECT_WINDOW`]; after that this fails and the game joins again.
    /// On failure the connection is left as it was. Streams of the old connection (push,
    /// files) are their owners' to open again.
    pub fn resume(&mut self) -> Result<(), Error> {
        let (quic, mut wire) = control(self.address, self.trust)?;
        let answer = ask(&mut wire, &format!("RESUME {VERSION} {}", self.token))?;
        let (player_id, token) = parse_joined(&answer)?;
        if player_id != self.player_id {
            return Err(Error::BadFrame);
        }
        // Every resume gives a new token; the old one is spent.
        self.quic = quic;
        self.wire = wire;
        self.token = token;
        self.lane = datagram::Lane::new(Instant::now());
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
        let (player_id, token) = parse_joined(&ask(&mut wire, &request)?)?;
        Ok(Self::seated(quic, wire, player_id, address, trust, token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_carries_an_opaque_token() {
        let token = "0123456789abcdef0123456789ABCDEF";
        let (id, kept) = parse_joined(&format!("JOINED 7 {token}")).unwrap();
        assert_eq!((id, kept.as_str()), (PlayerId::new(7), token));
        // Whatever word the server picks is sent back as it is.
        let (_, kept) = parse_joined("JOINED 7 some_Token-2").unwrap();
        assert_eq!(kept, "some_Token-2");
        for bad in [
            "JOINED 7".to_string(),
            "JOINED 7 a/b".to_string(),
            format!("JOINED 7 {}", "a".repeat(65)),
            format!("JOINED 7 {token} extra"),
            "JOINED x token".to_string(),
            "WELCOME 7 token".to_string(),
            String::new(),
        ] {
            assert!(matches!(parse_joined(&bad), Err(Error::BadFrame)), "{bad}");
        }
        assert!(matches!(parse_joined("ERROR full"), Err(Error::Full)));
        assert!(matches!(
            parse_joined("ERROR host-present"),
            Err(Error::BadFrame)
        ));
        assert!(matches!(parse_joined("ERROR"), Err(Error::BadFrame)));
        assert_eq!(PlayerId::new(42).to_string(), "42");
        assert_eq!(PlayerId::new(42).get(), 42);
    }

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
