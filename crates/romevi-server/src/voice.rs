// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Optional voice channel: a stream of a game's connection (`VOICEJOIN <version>`), acting for
//! the seat that connection holds without claiming another. Players hear only those near
//! them in their own routing bucket (`crate::buckets`).
use crate::{Link, Server, Shared};
use romevi_session::{Duplex, Error, PlayerId, VERSION, Wire};
use std::{sync::Mutex, time::Instant};
mod relay;
use relay::Presence;
pub(super) use relay::Relay;

impl Server {
    pub fn set_voice(&self, radius: f32) -> anyhow::Result<()> {
        let relay = Relay::new(radius).map_err(|e| anyhow::anyhow!("voice radius: {e}"))?;
        self.shared
            .voice
            .set(Mutex::new(relay))
            .map_err(|_| anyhow::anyhow!("voice already configured"))
    }
}

impl Shared {
    /// How far voices carry; none while voice is off.
    pub(crate) fn voice_radius(&self) -> Option<f32> {
        self.voice
            .get()
            .map(|relay| relay.lock().unwrap_or_else(|e| e.into_inner()).radius())
    }

    /// Turns voice on at `radius` metres, or changes how far it carries.
    pub(crate) fn set_voice_radius(&self, radius: f32) -> anyhow::Result<()> {
        match self.voice.get() {
            Some(relay) => relay
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_radius(radius)
                .map_err(|_| anyhow::anyhow!("the voice radius is 1 to 100 metres")),
            None => {
                let relay = Relay::new(radius)
                    .map_err(|_| anyhow::anyhow!("the voice radius is 1 to 100 metres"))?;
                self.voice
                    .set(Mutex::new(relay))
                    .map_err(|_| anyhow::anyhow!("voice was turned on meanwhile; try again"))
            }
        }
    }

    pub(super) fn serve_voice<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let identity = self.voice_identity(hello, link);
        let (id, generation) = match identity {
            Ok(identity) if self.voice.get().is_some() => identity,
            Ok(_) => return wire.write("ERROR voice-off"),
            Err(error) => return wire.write(&format!("ERROR {}", error.code())),
        };
        wire.write(&format!("VOICEJOINED {id}"))?;
        loop {
            let frame = wire.read_next()?;
            let roster = {
                let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                if self
                    .require_launcher
                    .load(std::sync::atomic::Ordering::Acquire)
                    && !lobby.seats.get(&id).is_some_and(|seat| {
                        lobby.players.contains_key(&id)
                            && seat
                                .launcher
                                .as_deref()
                                .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
                    })
                {
                    return wire.write("ERROR launcher");
                }
                if !lobby
                    .seats
                    .get(&id)
                    .is_some_and(|seat| seat.connection == generation && seat.left.is_none())
                {
                    return wire.write("ERROR key");
                }
                lobby
                    .players
                    .values()
                    .filter_map(|player| {
                        let seat = lobby.seats.get(&player.id)?;
                        let pose = player.motion?.transform?;
                        if seat.left.is_some() || seat.loaded != Some(lobby.world_epoch) {
                            return None;
                        }
                        Some(Presence {
                            id: player.id.get(),
                            position: pose.position(),
                            world: lobby.world_epoch,
                            bucket: lobby.entities.routing.bucket_of(player.id),
                        })
                    })
                    .collect::<Vec<_>>()
            };
            let relay = self.voice.get().ok_or(Error::Resource)?;
            let mut relay = relay.lock().map_err(|_| Error::Resource)?;
            relay.update(&roster);
            let response = match relay.answer(id.get(), &frame, Instant::now()) {
                Ok(response) => response,
                Err(romevi_voice::VoiceError::Position) => "ERROR voice-position".into(),
                Err(_) => "ERROR voice".into(),
            };
            drop(relay);
            wire.write(&response)?;
        }
    }

    /// `VOICEJOIN <version>`: the seat the stream's connection holds, while it holds it.
    fn voice_identity(&self, hello: &str, link: &Link) -> Result<(PlayerId, u64), Error> {
        let mut fields = hello.split_whitespace();
        if fields.next() != Some("VOICEJOIN") {
            return Err(Error::BadFrame);
        }
        if fields.next() != Some(VERSION) {
            return Err(Error::Version);
        }
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let (id, connection) = link.seat().ok_or(Error::Key)?;
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .seats
            .get(&id)
            .filter(|seat| seat.connection == connection && seat.left.is_none())
            .map(|_| (id, connection))
            .ok_or(Error::Key)
    }
}
