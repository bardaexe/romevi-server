// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Blips and markers: the registry refreshed with the players, games given what they should
//! see when their push stream opens, the maintenance, and what the registry wants sent and fired
//! carried out.

use super::Host;
use crate::resources::api::player;
use crate::resources::marks::{Live, MarksState, lock, refresh};
use romevi_session::PlayerId;
use romevi_session::packet::ToClient;
use std::time::Instant;

impl Host {
    /// Run `f` on the registry with the players read again and the world as it is now.
    fn with_marks<T>(&mut self, f: impl FnOnce(&mut crate::world::marks::Marks, &Live) -> T) -> T {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = lock(&self.marks);
        let book = &self.book;
        refresh(
            &mut state,
            &self.players,
            |id| player::is_spawned(book, id),
            shared.as_deref(),
        );
        let MarksState { registry, players } = &mut *state;
        let live = Live {
            players,
            world: shared,
        };
        f(registry, &live)
    }

    /// Player `id`'s push stream opened: their game is given every blip and marker they should
    /// see.
    pub(super) fn marks_for_new_stream(&mut self, id: u64) {
        self.with_marks(|marks, live| marks.ready(live, PlayerId::new(id)));
        self.marks_outgoing();
    }

    /// What the registry wants sent, sent (as packets: a busy resource never fills a game's
    /// order queue with marks); what resources should hear, fired.
    pub(super) fn marks_outgoing(&mut self) {
        let (sends, fired) = {
            let mut state = lock(&self.marks);
            (state.registry.take_sends(), state.registry.take_fired())
        };
        for (player, order) in sends {
            if let Ok(target) = i64::try_from(player.get()) {
                self.send(target, &ToClient::Order(order));
            }
        }
        for fired in fired {
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
    }

    /// The registry's maintenance (`crate::world::marks::Marks::maintain`), at most every
    /// [`crate::world::marks::MAINTAIN_EVERY`]: a game whose push stream closed is given nothing
    /// more first.
    pub fn marks_maintain(&mut self, now: Instant) {
        if self.marks_maintained.is_some_and(|at| {
            now.saturating_duration_since(at) < crate::world::marks::MAINTAIN_EVERY
        }) {
            return;
        }
        self.marks_maintained = Some(now);
        let listening: Vec<u64> = self.listeners.keys().copied().collect();
        self.with_marks(|marks, live| {
            for player in marks.ready_ids() {
                if !listening.contains(&player.get()) {
                    marks.unready(player);
                }
            }
            marks.maintain(live, now);
        });
        self.marks_outgoing();
    }
}
