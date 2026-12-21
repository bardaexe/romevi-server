// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' looks and weapon attachments follow what each game shows
//! (`crate::world::views::Scope`): before the orders waiting for a game are handed over, the
//! players that came into its view since are told as they are now, and the looks of players it
//! does not show are left out. All of it on the host's thread, so a change made after a player
//! came into view goes after what it was told then. Without a server (in tests) nothing is cut.
use std::collections::BTreeSet;

use romevi_session::{Order, PlayerId};

use super::Host;
use crate::resources::api::player::{attachments_of, with_looks};
use crate::world::views::cut_players;

impl Host {
    /// The orders waiting for each game with a push stream, cut to the players it shows; the
    /// players that came into its view told first.
    pub(super) fn scope_queues(&mut self) {
        let Some(hub) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let games: Vec<u64> = self.listeners.keys().copied().collect();
        for game in games {
            let shown = hub.shown_players(PlayerId::new(game));
            let told = self.told.entry(game).or_default();
            let entered: Vec<u64> = shown
                .iter()
                .map(|player| player.get())
                .filter(|player| !told.contains(player))
                .collect();
            *told = shown.iter().map(|player| player.get()).collect();
            for player in entered {
                let look = with_looks(&self.book, |looks| looks.entry(player));
                self.enqueue(game, look);
                self.enqueue(game, attachments_of(&self.book, player));
            }
            self.cut(game, &shown);
        }
    }

    /// `game`'s waiting orders with the looks of the players it does not show left out.
    fn cut(&mut self, game: u64, shown: &BTreeSet<PlayerId>) {
        let Some(queue) = self.queues.get_mut(&game) else {
            return;
        };
        let waiting: Vec<Order> = queue.drain(..).collect();
        queue.extend(
            waiting
                .into_iter()
                .filter_map(|order| cut_players(order, PlayerId::new(game), shown)),
        );
    }

    /// `game`'s push stream opened: it was told no player's look yet.
    pub(super) fn scope_forget(&mut self, game: u64) {
        self.told.remove(&game);
    }
}
