// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' loading screens and cameras over the sky on the host (the rules are
//! `crate::world::sky`): the games' words taken, and what they lead to carried out: the wishes sent, the
//! scripts' promises and hooks, and the bodies of the players above taken out of the world.

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::order::{Order, Spectate};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::json;

use super::Host;
use crate::resources::api::player::screens;
use crate::resources::api::player::sky::{SKY_TOLD, with_skies, with_skies_and_spawned};
use crate::world::sky::{Body, Heard, Refused};

/// The hook that tells resources of `heard`.
fn hook(heard: Heard) -> &'static str {
    match heard {
        Heard::Shown => "LoadingScreen.OnShown",
        Heard::Hidden => "LoadingScreen.OnHidden",
        Heard::Up => "SkyCamera.OnUp",
        Heard::Landed => "SkyCamera.OnLanded",
    }
}

impl Host {
    /// A word of `source`'s game: that it knows this, or where both are.
    pub(super) fn sky_report(&mut self, source: u64, packet: &ToServer) {
        with_skies(&self.book, |skies| match packet {
            ToServer::SkySupport { camera } => skies.supported(source, *camera),
            ToServer::SkyTold(told) => skies.heard(source, *told),
            _ => {}
        });
    }

    /// Player `id` joined, or their game connected anew: nothing is held of them.
    pub(super) fn sky_joined(&self, id: u64) {
        with_skies(&self.book, |skies| skies.joined(id, Instant::now()));
    }

    /// Player `id` leaves: the screen they use closes, and what their loading screen and camera waited for
    /// ends, while the resources still know them.
    pub(super) fn screens_left(&mut self, id: u64) {
        screens::left(&self.book, id);
        with_skies(&self.book, |skies| skies.left(id));
        self.sky_outgoing();
    }

    /// The holds' clock: those that took too long end.
    pub fn sky_maintain(&mut self, now: Instant) {
        with_skies_and_spawned(&self.book, |skies, spawned| skies.maintain(spawned, now));
    }

    /// What the holds and the games' words lead to is carried out. Whether there was anything.
    pub(super) fn sky_outgoing(&mut self) -> bool {
        let out = with_skies(&self.book, |skies| skies.take());
        if out == crate::world::sky::Out::default() {
            return false;
        }
        for (id, body) in out.bodies {
            self.body_above(id, body);
        }
        for (id, wish) in out.wishes {
            if let Ok(target) = i64::try_from(id) {
                self.send(target, &ToClient::Sky(wish));
            }
        }
        for (id, line) in out.lines {
            warn!("player", "{} · #{id}: {line}", self.name(id));
        }
        for (token, refused) in out.settled {
            let why = refused.map(Refused::word);
            self.runtime.fire(SKY_TOLD, &[json!(token), json!(why)]);
        }
        for (id, heard) in out.heard {
            self.runtime.fire(hook(heard), &[json!(id)]);
        }
        true
    }

    /// Player `id`'s body is out of the world, or back in it.
    fn body_above(&self, id: u64, body: Body) {
        let (above, at) = match body {
            Body::Above(at) => (true, at),
            Body::Back => (false, None),
        };
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            shared.dispatch(shared.world(|world| world.held_above(PlayerId::new(id), above, at)));
        }
        // To the anti-cheat they are what a spectator is: hidden, still and unhurt by a resource's word.
        let watching = Spectate {
            on: above,
            ..Spectate::default()
        };
        self.told_order(id, &Order::Spectate(watching));
    }
}
