// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `VOICE` lane of the connection, for a voice worker on a thread of its own: frames go out
//! at once on the connection the seat holds now, and frames of others wait here until taken.
//! The game's own thread takes every datagram from the connection (its syncs' answers among
//! them) and puts the lane's here.
use super::Connection;
use romevi_session::datagram::voice;
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex},
};

/// Frames of others kept until taken; one more pushes out the oldest (two seconds of four
/// speakers).
const MAX_WAITING: usize = 200;

/// What the voice lane and the game's thread share.
#[derive(Default)]
pub(crate) struct Shared {
    /// The connection the seat holds now (another after a resume); none before the seat.
    quic: Mutex<Option<romevi_quic::Connection>>,
    waiting: Mutex<VecDeque<Vec<u8>>>,
}

impl Shared {
    pub(super) fn connected(&self, quic: &romevi_quic::Connection) {
        *self.quic.lock().unwrap_or_else(|e| e.into_inner()) = Some(quic.clone());
    }

    /// A datagram of the lane arrived.
    pub(super) fn arrived(&self, bytes: Vec<u8>) {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        if waiting.len() >= MAX_WAITING {
            waiting.pop_front();
        }
        waiting.push_back(bytes);
    }
}

/// The voice lane of a [`Connection`], to send and take its datagrams from any thread.
#[derive(Clone)]
pub struct VoiceLane {
    shared: Arc<Shared>,
}

impl VoiceLane {
    /// Sends one datagram of the lane, as `romevi_session::datagram::voice::speak` makes it.
    pub fn send(&self, datagram: &[u8]) -> io::Result<()> {
        if !voice::is_voice(datagram) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not voice"));
        }
        let quic = self
            .shared
            .quic
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        quic.send_datagram(datagram)
    }

    /// The datagrams of the lane that came since the last call, oldest first.
    pub fn take(&self) -> Vec<Vec<u8>> {
        let mut waiting = self
            .shared
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        waiting.drain(..).collect()
    }
}

impl Connection {
    /// The connection's voice lane. Frames of others reach it while the game synchronizes.
    pub fn voice_lane(&self) -> VoiceLane {
        VoiceLane {
            shared: Arc::clone(&self.voice),
        }
    }

    /// One datagram that arrived: the voice lane's wait for the voice worker, the rest are the
    /// sync lane's.
    pub(super) fn arrived(
        &mut self,
        bytes: &[u8],
        now: std::time::Instant,
    ) -> Result<(), romevi_session::Error> {
        if voice::is_voice(bytes) {
            self.voice.arrived(bytes.to_vec());
            return Ok(());
        }
        self.lane.incoming(bytes, now)
    }
}
