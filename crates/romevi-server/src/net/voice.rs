// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Optional voice: frames of speech on the `VOICE` datagram lane of a game's connection, acting
//! for the seat that connection holds. Players hear those near them in their own routing bucket
//! (`crate::world::buckets`), as far as each speaker's range carries, and the members of the
//! channels they share wherever they are in the world (`crate::world::voice`).
use std::{
    collections::BTreeMap,
    sync::{Mutex, atomic::Ordering},
    time::Instant,
};

use crate::{
    Server,
    app::{Hub, Requester},
    config::{Setting, Takes, VOICE_RADIUS, Value, place},
};
use romevi_session::{
    Error, Order, PlayerId,
    datagram::{
        Packet,
        voice::{self, Heard},
    },
    resource::Event,
};

mod playback;
mod playing;
mod relay;
use crate::world::decisions::Decisions;
use crate::world::voice::{Talk, effects::Effects};
pub(crate) use playing::Playing;
use relay::Presence;
pub(crate) use relay::Relay;

/// The setting of voice: how far voices carry (kept by the reader as server.toml gives it, and
/// by the relay).
pub(crate) const SETTINGS: &[Setting] = &[Setting::live(
    "voice_radius",
    place("voice", "radius"),
    Takes::Number(
        *VOICE_RADIUS.start() as f64,
        *VOICE_RADIUS.end() as f64,
        " metres",
    ),
    Value::Unset,
    module_path!(),
)
.not_a_variable()];

/// What the console says to a radius it cannot take.
const RADIUS_RANGE: &str = "the voice radius is 1 to 100 metres";

/// Who a frame of speech goes to, and how they hear it.
struct Listener {
    id: u64,
    heard: Heard,
    /// In percent.
    volume: u8,
    /// The id of the effect they hear it through.
    effect: u8,
}

/// The events that tell the resources each player started or stopped talking.
fn talking_events(changes: impl Iterator<Item = (u64, bool)>) -> Vec<(u64, Event)> {
    changes
        .filter_map(|(id, talking)| {
            let args = vec![serde_json::json!(id), serde_json::json!(talking)];
            Some((id, Event::new(crate::world::voice::TALKING, args).ok()?))
        })
        .collect()
}

impl Server {
    /// Turns voice on at start-up: voices carry `radius` metres (1 to 100). Refused once the
    /// resources run: their first lines would have found it off.
    pub fn set_voice(&self, radius: f32) -> anyhow::Result<()> {
        const TAKEN: &str = "voice is already configured";
        if self.shared.voice.get().is_some() {
            anyhow::bail!(TAKEN);
        }
        if self.shared.resources.get().is_some() {
            anyhow::bail!("voice is turned on before the resources start");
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

    /// A frame of speech from `member`'s connection at `now`: the datagrams that hand it on,
    /// each with the number of the connection it goes to. Refused when voice is off, the frame
    /// is malformed, or the relay does not take it (no position, too fast, replayed).
    pub(crate) fn voice_datagram(
        &self,
        member: &Requester,
        packet: &Packet<'_>,
        now: Instant,
    ) -> Result<Vec<(u64, Vec<u8>)>, Error> {
        let Some(relay) = self.voice.get() else {
            return Err(Error::BadFrame);
        };
        let (sequence, speech) = voice::spoken(packet)?;
        let (roster, connections) = self.voice_roster(member.id, member.connection)?;
        let speaker = member.id.get();
        let (listeners, started, recordable): (Vec<Listener>, bool, bool) = {
            let mut relay = relay.lock().unwrap_or_else(|e| e.into_inner());
            let heard = relay
                .route(speaker, sequence, &roster, now)
                .map_err(|_| Error::Rate)?;
            let started = relay.talk.heard(speaker, now);
            let recordable = relay.talk.may_record(speaker, member.connection);
            let listeners = heard
                .into_iter()
                .map(|(id, heard)| Listener {
                    id,
                    heard,
                    volume: relay.volume(id, speaker, &heard),
                    effect: relay.effect(id, speaker, &heard),
                })
                .collect();
            (listeners, started, recordable)
        };
        if started {
            self.tell_talking(&[(speaker, true)]);
        }
        let mut out = Vec::with_capacity(listeners.len());
        for listener in listeners {
            let Some(&connection) = connections.get(&listener.id) else {
                continue;
            };
            let frame = voice::Relayed {
                speaker,
                heard: listener.heard,
                sequence,
                volume: listener.volume,
                effect: listener.effect,
                recordable,
                speech,
            };
            out.push((connection, voice::relay(&frame)?));
        }
        Ok(out)
    }

    /// The talkers whose last frame is a while old at `now` stopped: the events that tell the
    /// resources. Called from the resources' own turns.
    pub(crate) fn voice_quiet(&self, now: Instant) -> Vec<(u64, Event)> {
        let stopped = self.voice_talk(|talk| talk.quiet(now)).unwrap_or_default();
        talking_events(stopped.into_iter().map(|id| (id, false)))
    }

    /// Tells the resources who started talking.
    fn tell_talking(&self, changes: &[(u64, bool)]) {
        if let Some(service) = self.resources.get() {
            service.events(talking_events(changes.iter().copied()));
        }
    }

    /// What scripts set about voice, through `change`; none while voice is off.
    pub(crate) fn voice_talk<R>(&self, change: impl FnOnce(&mut Talk) -> R) -> Option<R> {
        let relay = self.voice.get()?;
        Some(change(
            &mut relay.lock().unwrap_or_else(|e| e.into_inner()).talk,
        ))
    }

    /// The voice effects as a game gets them when its push stream opens; none while voice is off
    /// or no effect is defined.
    pub(crate) fn voice_effects_order(&self) -> Option<Order> {
        self.voice_talk(|talk| (!talk.effects.is_empty()).then(|| talk.effects.order()))?
    }

    /// Changes the table of voice effects through `change`; when it says it did, every game
    /// gets the table. None while voice is off.
    pub(crate) fn change_voice_effects<E>(
        &self,
        change: impl FnOnce(&mut Effects) -> Result<bool, E>,
    ) -> Option<Result<bool, E>> {
        let (changed, order) = self.voice_talk(|talk| {
            let changed = change(&mut talk.effects);
            (changed, talk.effects.order())
        })?;
        if matches!(changed, Ok(true)) {
            self.dispatch(Decisions {
                everyone: vec![order],
                ..Decisions::default()
            });
        }
        Some(changed)
    }

    /// Checks the seat is still this connection's (and its launcher lease still valid, where
    /// one is required), and lists the players voice can place: seated, loaded in the current
    /// world, with a position the server accepted, in id order; and the number of each one's
    /// connection.
    fn voice_roster(
        &self,
        id: PlayerId,
        connection: u64,
    ) -> Result<(Vec<Presence>, BTreeMap<u64, u64>), Error> {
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
            (presences(&lobby), lease)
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
        Ok(split(roster))
    }

    /// The players voice can place, and the number of each one's connection: what a playback is
    /// heard by (`playing`).
    fn playback_roster(&self) -> (Vec<Presence>, BTreeMap<u64, u64>) {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        split(presences(&lobby))
    }
}

/// The players voice can place: seated, loaded in the current world, with a position the server
/// accepted, in id order; each with the number of their connection.
fn presences(lobby: &crate::app::Lobby) -> Vec<(Presence, u64)> {
    let world = lobby.world_epoch;
    lobby
        .seats
        .iter()
        .filter(|(_, seat)| seat.left.is_none() && seat.loaded == Some(world))
        .filter_map(|(player, seat)| {
            let pose = lobby.players.get(player)?.motion?.transform?;
            let presence = Presence {
                id: player.get(),
                position: pose.position(),
                world,
                bucket: lobby.entities.routing.bucket_of(*player),
            };
            Some((presence, seat.connection))
        })
        .collect()
}

/// The roster and each player's connection, apart.
fn split(roster: Vec<(Presence, u64)>) -> (Vec<Presence>, BTreeMap<u64, u64>) {
    let connections = roster
        .iter()
        .map(|(presence, connection)| (presence.id, *connection))
        .collect();
    (roster.into_iter().map(|(p, _)| p).collect(), connections)
}
