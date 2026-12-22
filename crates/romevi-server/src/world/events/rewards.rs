// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What an event pays: cash a player's game reports it gained while they take part in one, or
//! shortly after, counts as that event's, up to the owner's limit for each player and event.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::{Events, Program, Running};

/// Cash gained this long after an event ended is still that event's.
pub(crate) const PAYS_AFTER: Duration = Duration::from_secs(30);

/// An event that is over, as long as it may still pay.
#[derive(Clone, Debug)]
pub(super) struct Over {
    id: u32,
    program: &'static Program,
    ended: Instant,
    /// Who took part, and what each gained.
    paid: BTreeMap<PlayerId, i64>,
}

/// What a player may still gain from an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reward {
    pub(crate) event: u32,
    /// What they gained from it so far.
    pub(crate) total: i64,
    /// What is left of the owner's limit.
    pub(crate) left: i64,
}

impl Events {
    /// The event cash `player` gains now is from, the latest they take part in, with what
    /// `limit` leaves of it. None when they take part in none.
    pub(crate) fn reward(&self, player: PlayerId, limit: i64, now: Instant) -> Option<Reward> {
        let running = self
            .running
            .iter()
            .rev()
            .filter(|(_, running)| running.parts.contains_key(&player))
            .map(|(id, running)| (*id, running.paid.get(&player).copied().unwrap_or(0)));
        let over = self
            .over
            .iter()
            .rev()
            .filter(|over| now.saturating_duration_since(over.ended) <= PAYS_AFTER)
            .filter_map(|over| Some((over.id, *over.paid.get(&player)?)));
        let (event, total) = running.chain(over).next()?;
        Some(Reward {
            event,
            total,
            left: (limit - total).max(0),
        })
    }

    /// What event `id` is: one that runs, waits for the resources or was over lately.
    pub(crate) fn program_of(&self, id: u32) -> Option<&'static Program> {
        match self.running.get(&id) {
            Some(running) => Some(running.program),
            None => self
                .over
                .iter()
                .find(|over| over.id == id)
                .map(|over| over.program),
        }
    }

    /// `player` gained `amount` from event `id`.
    pub(crate) fn paid(&mut self, id: u32, player: PlayerId, amount: i64) {
        let book = match self.running.get_mut(&id) {
            Some(running) => &mut running.paid,
            None => match self.over.iter_mut().find(|over| over.id == id) {
                Some(over) => &mut over.paid,
                None => return,
            },
        };
        let gained = book.entry(player).or_default();
        *gained = gained.saturating_add(amount);
    }

    /// Event `id` is over: it pays for a while longer. Those that no longer do are forgotten.
    pub(super) fn remember(&mut self, id: u32, running: &Running, now: Instant) {
        self.over
            .retain(|over| now.saturating_duration_since(over.ended) <= PAYS_AFTER);
        let gained = |player: &PlayerId| running.paid.get(player).copied().unwrap_or(0);
        self.over.push(Over {
            id,
            program: running.program,
            ended: now,
            paid: running
                .parts
                .keys()
                .map(|player| (*player, gained(player)))
                .collect(),
        });
    }
}
