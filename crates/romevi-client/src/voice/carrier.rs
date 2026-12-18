// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What carries voice: the `VOICE` lane of the seat's connection, swapped when the game joins
//! again (a new connection has a new lane) and taken away when it leaves.

use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use romevi_link::VoiceLane;
use romevi_voice::client::Transport;

/// The seat's voice lane, while the game has a seat.
pub(super) struct Carrier {
    lane: Mutex<Option<VoiceLane>>,
}

impl Carrier {
    pub(super) const fn new() -> Self {
        Self {
            lane: Mutex::new(None),
        }
    }

    /// The lane held. A thread that panicked while holding it left a whole value (it is only
    /// replaced), so a poisoned lock is taken as it is.
    fn held(&self) -> MutexGuard<'_, Option<VoiceLane>> {
        self.lane.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The game has a seat (again): voice goes over its connection's lane.
    pub(super) fn seated(&self, lane: VoiceLane) {
        *self.held() = Some(lane);
    }

    /// The game left the server: nothing carries voice.
    pub(super) fn left(&self) {
        *self.held() = None;
    }

    pub(super) fn is_seated(&self) -> bool {
        self.held().is_some()
    }

    fn lane(&self) -> Option<VoiceLane> {
        self.held().clone()
    }
}

impl Transport for &'static Carrier {
    fn send(&self, datagram: &[u8]) -> io::Result<()> {
        match self.lane() {
            Some(lane) => lane.send(datagram),
            None => Err(io::ErrorKind::NotConnected.into()),
        }
    }

    fn receive(&self, wait: Duration) -> io::Result<Vec<Vec<u8>>> {
        match self.lane() {
            Some(lane) => lane.wait(Instant::now() + wait),
            None => {
                std::thread::sleep(wait);
                Ok(Vec::new())
            }
        }
    }
}
