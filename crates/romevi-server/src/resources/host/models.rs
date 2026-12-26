// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models scripts ask about (`crate::world::models`): each asked of a game, and what the games
//! answer taken in.

use super::Host;
use crate::resources::models::lock;
use romevi_session::Order;
use romevi_session::model::{Ask, Facts};
use std::time::Instant;

impl Host {
    /// Ask the games in the world for the models that wait.
    pub fn models_maintain(&mut self, now: Instant) {
        let games: Vec<u64> = self.in_world.iter().copied().collect();
        let asks = lock(&self.models).due(now, &games);
        for (player, model) in asks {
            self.enqueue(player, Order::Model(Ask { model }));
        }
    }

    /// Player `id` left: the photos and models their game was asked for come no more, and their
    /// recordings end.
    pub(super) fn asks_gone(&mut self, id: u64) {
        self.photos.remove(&id);
        crate::resources::recordings::lock(&self.recordings).player_left(id, Instant::now());
        lock(&self.models).left(id);
    }

    /// What `source`'s game says a model is.
    pub(super) fn model_told(&mut self, source: u64, facts: Facts) {
        lock(&self.models).told(source, facts);
    }
}
