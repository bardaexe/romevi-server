// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Requests on the control stream and the streams a connection opens.

use super::Connection;
use crate::{
    FilesLink, Listener, Stream,
    error::{closed, transport},
    quic,
};
use romevi_session::{
    CONNECT_TIMEOUT, Error, FREE_ROAM, Files, ROSTER_LIMIT, Snapshot, Wire, packet, parse_snapshot,
};
use std::time::Instant;

/// Write a request on a control stream and read the server's answer to it.
pub(crate) fn ask(wire: &mut Wire<Stream>, request: &str) -> Result<String, Error> {
    wire.write(request)?;
    wire.read()
}

impl Connection {
    /// Move the connection to a new local port (a new network, a router that forgot it): the
    /// server checks the new path and the seat stays the connection's.
    pub fn rebind(&self) -> Result<(), Error> {
        Ok(self.quic.endpoint().rebind().map_err(transport)?)
    }

    /// The server's key, as its connection proved it.
    pub fn server_key(&self) -> Option<quic::Fingerprint> {
        self.quic.server_key()
    }

    /// Why the connection ended, once it has.
    pub fn closed(&self) -> Option<Error> {
        self.quic.closed().map(closed)
    }

    /// Open the files stream: the files of the resources' pages (`UI`, `BLOB`), sent after
    /// everything else on the connection. Open it again after [`Connection::resume`]: a stream
    /// belongs to the connection it was opened on.
    pub fn files(&self) -> Result<Files<Stream>, Error> {
        self.files_link().open()
    }

    /// What opens a files stream on this connection later, from another thread.
    pub fn files_link(&self) -> FilesLink {
        FilesLink(self.quic.clone())
    }

    /// What opens the capture stream (the player's recordings) on this connection, from another
    /// thread.
    pub fn capture_link(&self) -> crate::CaptureLink {
        crate::CaptureLink(self.quic.clone())
    }

    /// A new stream on this connection for a companion channel (voice): its first line says
    /// what it is, and the seat is the connection's.
    pub fn open_stream(&self) -> Result<quic::Stream, Error> {
        Ok(self
            .quic
            .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
            .map_err(transport)?)
    }

    /// Tell the server the game is in the world of `world_epoch` in free roam, its story ended
    /// (`LOADED <epoch> free-roam`). Until a game says so, the server sends it no other player
    /// and ignores its state.
    pub fn report_loaded(&mut self, world_epoch: u64) -> Result<(), Error> {
        self.wire
            .write(&format!("LOADED {world_epoch} {FREE_ROAM}"))?;
        self.acknowledged()
    }

    /// Open the push stream: what the server sends this player on its own (events, packets)
    /// arrives on the [`Listener`] as soon as the server has it. Open it again after
    /// [`Connection::resume`]: a stream ends when its seat is taken back.
    pub fn listen(&self) -> Result<Listener, Error> {
        Listener::open(&self.quic)
    }

    /// Send the server a packet (`PUSH`).
    pub fn push(&mut self, packet: &packet::ToServer) -> Result<(), Error> {
        self.push_all(std::slice::from_ref(packet)).map(|_| ())
    }

    /// Send the server as many of `packets` as fit in one `PUSH`, in order; how many went.
    pub fn push_all(&mut self, packets: &[packet::ToServer]) -> Result<usize, Error> {
        let mut bytes = Vec::new();
        let mut sent = 0;
        for packet in packets {
            let encoded = packet.encode()?;
            if sent > 0 && bytes.len() + 1 + encoded.len() > packet::MAX_PACKET {
                break;
            }
            if sent > 0 {
                bytes.push(b'\n');
            }
            bytes.extend_from_slice(&encoded);
            sent += 1;
        }
        if sent == 0 {
            return Ok(0);
        }
        self.wire
            .write_with_bytes(&format!("PUSH {}", bytes.len()), &bytes)?;
        self.acknowledged().map(|()| sent)
    }

    /// The server's answer to a request that is either done or refused: `OK`, or `ERROR <code>`.
    pub(crate) fn acknowledged(&mut self) -> Result<(), Error> {
        let frame = self.wire.read()?;
        if frame == "OK" {
            return Ok(());
        }
        // A code followed by more words is not a code this side knows.
        Err(frame
            .strip_prefix("ERROR ")
            .map_or(Error::BadFrame, Error::from_code))
    }
}

impl Connection {
    /// The roster as the server has it now (`POLL`, answered `STATE`).
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        self.wire.write("POLL")?;
        parse_snapshot(&self.wire.read_within(ROSTER_LIMIT)?)
    }
}
