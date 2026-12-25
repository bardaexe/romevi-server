// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Particle effects: the registry refreshed with the players, games given the loops near them
//! when their push stream opens, the maintenance, and what the registry wants sent carried out.

use super::Host;
use crate::resources::particles::{Live, ParticlesState, lock, refresh};
use crate::world::particles::Particles;
use romevi_session::PlayerId;
use romevi_session::packet::ToClient;
use std::time::Instant;

impl Host {
    /// Run `f` on the registry with the players read again and the world as it is now.
    fn with_particles<T>(&mut self, f: impl FnOnce(&mut Particles, &Live) -> T) -> T {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = lock(&self.particles);
        refresh(&mut state, &self.players, shared.as_deref());
        let ParticlesState {
            registry, players, ..
        } = &mut *state;
        let live = Live {
            players,
            world: shared,
        };
        f(registry, &live)
    }

    /// Player `id`'s push stream opened: their game is given the loops near them.
    pub(super) fn particles_for_new_stream(&mut self, id: u64) {
        self.with_particles(|particles, live| particles.ready(live, PlayerId::new(id)));
        self.particles_outgoing();
    }

    /// What the registry wants sent, sent as packets.
    pub(super) fn particles_outgoing(&mut self) {
        let sends = lock(&self.particles).registry.take_sends();
        for (player, order) in sends {
            if let Ok(target) = i64::try_from(player.get()) {
                self.send(target, &ToClient::Order(order));
            }
        }
    }

    /// The registry's maintenance (`crate::world::particles::Particles::maintain`), at most every
    /// [`crate::world::particles::MAINTAIN_EVERY`]: a game whose push stream closed is given
    /// nothing more first.
    pub fn particles_maintain(&mut self, now: Instant) {
        {
            let mut state = lock(&self.particles);
            if state.maintained.is_some_and(|at| {
                now.saturating_duration_since(at) < crate::world::particles::MAINTAIN_EVERY
            }) {
                return;
            }
            state.maintained = Some(now);
        }
        let listening: Vec<u64> = self.listeners.keys().copied().collect();
        self.with_particles(|particles, live| {
            for player in particles.ready_ids() {
                if !listening.contains(&player.get()) {
                    particles.unready(player);
                }
            }
            particles.maintain(live, now);
        });
        self.particles_outgoing();
    }
}
