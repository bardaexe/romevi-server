// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Optional voice channel: a stream of a game's connection (`VOICEJOIN <version>`), acting for
//! the seat that connection holds without claiming another. Players hear only those near
//! them in their own routing bucket (`crate::world::buckets`).
use std::{
    sync::{Mutex, atomic::Ordering},
    time::Instant,
};

use crate::{
    Server,
    app::Hub,
    config::{Setting, Takes, VOICE_RADIUS, Value, When},
    net::Link,
};
use romevi_session::{Duplex, Error, PlayerId, VERSION, Wire};
use romevi_voice::VoiceError;

mod relay;
use relay::Presence;
pub(crate) use relay::Relay;

/// The setting of voice: how far voices carry (kept by the reader as server.cfg gives it, and
/// by the relay).
pub(crate) const SETTINGS: &[Setting] = &[Setting {
    name: "voice_radius",
    takes: Takes::Number(
        *VOICE_RADIUS.start() as f64,
        *VOICE_RADIUS.end() as f64,
        " metres",
    ),
    default: Value::Unset,
    owner: module_path!(),
    when: When::Live,
    variable: false,
}];

/// What the console says to a radius it cannot take.
const RADIUS_RANGE: &str = "the voice radius is 1 to 100 metres";

impl Server {
    /// Turns voice on at start-up: voices carry `radius` metres (1 to 100).
    pub fn set_voice(&self, radius: f32) -> anyhow::Result<()> {
        const TAKEN: &str = "voice is already configured";
        if self.shared.voice.get().is_some() {
            anyhow::bail!(TAKEN);
        }
        self.shared.switch_voice_on(radius, TAKEN)
    }
}

impl Hub {
    /// Starts the relay at `radius`. `taken` is what to say when another caller turned voice
    /// on first.
    fn switch_voice_on(&self, radius: f32, taken: &str) -> anyhow::Result<()> {
        match Relay::new(radius) {
            Err(_) => anyhow::bail!(RADIUS_RANGE),
            Ok(relay) => match self.voice.set(Mutex::new(relay)) {
                Ok(()) => Ok(()),
                Err(_) => anyhow::bail!("{taken}"),
            },
        }
    }

    /// How far voices carry; none while voice is off.
    pub(crate) fn voice_radius(&self) -> Option<f32> {
        self.voice
            .get()
            .map(|relay| relay.lock().unwrap_or_else(|e| e.into_inner()).radius())
    }

    /// The console's `set voice_radius <m>`: voices carry `radius` metres from now on, turning
    /// voice on if it was off. Voice is not turned off live.
    pub(crate) fn set_voice_radius(&self, radius: f32) -> anyhow::Result<()> {
        if let Some(relay) = self.voice.get() {
            return relay
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_radius(radius)
                .map_err(|_| anyhow::anyhow!(RADIUS_RANGE));
        }
        self.switch_voice_on(radius, "voice was just turned on; try again")
    }

    /// One voice stream for the seat `link` holds: `VOICEJOINED <id>`, then one answer to each
    /// request until the game ends the stream (whose error is returned as it is) or its seat
    /// is no longer this connection's.
    pub(crate) fn serve_voice<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let (id, connection) = match self.voice_identity(hello, link) {
            Ok(seat) => seat,
            Err(error) => return wire.write(&format!("ERROR {}", error.code())),
        };
        let Some(relay) = self.voice.get() else {
            return wire.write("ERROR voice-off");
        };
        wire.write(&format!("VOICEJOINED {}", id.get()))?;
        loop {
            // No time limit: a quiet player asks again when it has something to say or hear.
            let request = wire.read_next()?;
            let roster = match self.voice_roster(id, connection) {
                Ok(roster) => roster,
                Err(refusal) => return wire.write(&format!("ERROR {}", refusal.code())),
            };
            let answer = {
                let mut relay = relay.lock().unwrap_or_else(|e| e.into_inner());
                relay.update(&roster);
                relay.answer(id.get(), &request, Instant::now())
            };
            match answer {
                Ok(reply) => wire.write(&reply)?,
                Err(VoiceError::Position) => wire.write("ERROR voice-position")?,
                Err(_) => wire.write("ERROR voice")?,
            }
        }
    }

    /// The seat a voice hello speaks for: exactly `VOICEJOIN <version>`, on a connection that
    /// holds its seat now. The hello carries no token; the connection is the proof.
    fn voice_identity(&self, hello: &str, link: &Link) -> Result<(PlayerId, u64), Error> {
        let mut fields = hello.split_whitespace();
        let (Some("VOICEJOIN"), Some(version), None) =
            (fields.next(), fields.next(), fields.next())
        else {
            return Err(Error::BadFrame);
        };
        if version != VERSION {
            return Err(Error::Version);
        }
        let (id, connection) = link.seat().ok_or(Error::Key)?;
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let held = lobby
            .seats
            .get(&id)
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none());
        if held {
            Ok((id, connection))
        } else {
            Err(Error::Key)
        }
    }

    /// Checks the seat is still this connection's (and its launcher lease still valid, where
    /// one is required), and lists the players voice can place: seated, loaded in the current
    /// world, with a position the server accepted. Players come in id order.
    fn voice_roster(&self, id: PlayerId, connection: u64) -> Result<Vec<Presence>, Error> {
        let (roster, lease) = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let Some(seat) = lobby
                .seats
                .get(&id)
                .filter(|seat| seat.connection == connection && seat.left.is_none())
            else {
                return Err(Error::Key);
            };
            let lease = (
                seat.link.launcher.clone(),
                seat.profile,
                lobby.players.contains_key(&id),
            );
            let world = lobby.world_epoch;
            let roster = lobby
                .seats
                .iter()
                .filter(|(_, seat)| seat.left.is_none() && seat.loaded == Some(world))
                .filter_map(|(player, _)| {
                    let pose = lobby.players.get(player)?.motion?.transform?;
                    Some(Presence {
                        id: player.get(),
                        position: pose.position(),
                        world,
                        bucket: lobby.entities.routing.bucket_of(*player),
                    })
                })
                .collect();
            (roster, lease)
        };
        // The lease is checked outside the lobby's lock, as the other handlers do.
        if self.require_launcher.load(Ordering::Acquire) {
            let (launcher, profile, present) = lease;
            let valid = present
                && launcher
                    .as_deref()
                    .is_some_and(|token| self.launchers.valid(token, profile));
            if !valid {
                return Err(Error::Launcher);
            }
        }
        Ok(roster)
    }
}

#[cfg(test)]
mod stream_tests;
