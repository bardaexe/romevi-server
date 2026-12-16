// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Optional voice channel: a stream of a game's connection (`VOICEJOIN <version>`), acting for
//! the seat that connection holds without claiming another. Players hear only those near
//! them in their own routing bucket (`crate::buckets`).
use crate::{Link, Server, Shared};
use romevi_session::{Duplex, Error, Wire};
mod relay; // B-h stub
pub(super) use relay::Relay; // B-h stub
impl Server { pub fn set_voice(&self, _radius: f32) -> anyhow::Result<()> { todo!("B-h §5.1 set_voice") } }
impl Shared { // B-h stub
    /// How far voices carry; none while voice is off.
    pub(crate) fn voice_radius(&self) -> Option<f32> {
        self.voice
            .get()
            .map(|relay| relay.lock().unwrap_or_else(|e| e.into_inner()).radius())
    }

    pub(crate) fn set_voice_radius(&self, _radius: f32) -> anyhow::Result<()> { todo!("B-h §5.2 set_voice_radius") }
    pub(super) fn serve_voice<S: Duplex>(&self, _wire: Wire<S>, _hello: &str, _link: &Link) -> Result<(), Error> { todo!("B-h §5.3 serve_voice") }
} // B-h stub
