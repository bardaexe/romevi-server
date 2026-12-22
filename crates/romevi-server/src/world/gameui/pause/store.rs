// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of the pause menu, and the players and resources coming and going.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use romevi_session::gameui::pause as wire;
use romevi_session::packet::ToClient;

use super::TELL_DROPPED;
use super::entries::Entry;
use super::fired::Fired;
use super::spec::{Own, Page, SentRow};

/// A page of a resource.
pub(super) struct Kept {
    pub(super) resource: String,
    pub(super) page: Page,
    pub(super) own: BTreeMap<u64, Own>,
}

/// A page a player's game has.
pub(super) struct Held {
    pub(super) serial: u32,
    pub(super) rows: Vec<SentRow>,
    pub(super) sent: Instant,
    /// It changed since.
    pub(super) stale: bool,
    /// It is one of their entries' pages, not only one opened from a row.
    pub(super) tab: bool,
    /// The tab it was opened in from another page's row.
    pub(super) within: Option<u32>,
}

/// One player's pause menu.
#[derive(Default)]
pub(super) struct PlayerMenu {
    /// What their game said it can do: nothing until it says.
    pub(super) support: wire::Support,
    /// The entries and the changes to the game's own as last sent.
    pub(super) entries: Vec<wire::Entry>,
    pub(super) game: Vec<wire::GameEntry>,
    pub(super) held: BTreeMap<u32, Held>,
    /// The page on screen, last, and the ones of its tab it was opened over.
    pub(super) open: Vec<u32>,
    /// The page a script opened, while it is open.
    pub(super) scripted: Option<u32>,
    pub(super) asked: Option<Instant>,
    pub(super) backed_out: Option<Instant>,
    /// When the reports of the last second came.
    pub(super) presses: VecDeque<Instant>,
    pub(super) openings: VecDeque<Instant>,
}

/// What a resource changed of one of the game's own entries.
pub(super) struct GameChange {
    pub(super) resource: String,
    pub(super) entry: wire::GameEntry,
}

/// Every resource's part of the pause menu.
#[derive(Default)]
pub(crate) struct Pause {
    pub(super) next_page: u32,
    pub(super) next_entry: u32,
    pub(super) next_serial: u32,
    pub(super) pages: BTreeMap<u32, Kept>,
    pub(super) entries: BTreeMap<u32, Entry>,
    /// The later wins.
    pub(super) game: Vec<GameChange>,
    pub(super) players: BTreeMap<u64, PlayerMenu>,
    pub(super) out: Vec<(u64, ToClient)>,
    pub(super) fired: Vec<Fired>,
    /// Reports past the rate since the log was last told, and when that was.
    pub(super) dropped: u64,
    pub(super) told: Option<Instant>,
}

/// The number after `last`, never 0.
pub(super) fn following(last: &mut u32) -> u32 {
    *last = last.wrapping_add(1).max(1);
    *last
}

impl Pause {
    /// What is to be sent, to whom, oldest first.
    pub(in crate::world::gameui) fn take_out(&mut self) -> Vec<(u64, ToClient)> {
        std::mem::take(&mut self.out)
    }

    /// What resources are to hear, oldest first.
    pub(in crate::world::gameui) fn take_fired(&mut self) -> Vec<Fired> {
        std::mem::take(&mut self.fired)
    }

    /// How many reports were past the rate, for the log: at most once a minute.
    pub(crate) fn take_dropped(&mut self, now: Instant) -> u64 {
        let due = self
            .told
            .is_none_or(|told| now.saturating_duration_since(told) >= TELL_DROPPED);
        if self.dropped == 0 || !due {
            return 0;
        }
        self.told = Some(now);
        std::mem::take(&mut self.dropped)
    }

    /// What `player`'s game can do.
    pub(crate) fn support(&self, player: u64) -> wire::Support {
        self.players
            .get(&player)
            .map_or_else(wire::Support::default, |menu| menu.support)
    }

    /// `player`'s game reconnected: it has nothing of what was sent, and says again what it can
    /// do. Their own versions and values stay.
    pub(in crate::world::gameui) fn reconnected(&mut self, player: u64) {
        self.close_all(player, "left");
        self.players.remove(&player);
    }

    /// `player` left: their versions and values go too.
    pub(in crate::world::gameui) fn left(&mut self, player: u64) {
        self.reconnected(player);
        for kept in self.pages.values_mut() {
            kept.own.remove(&player);
        }
        for entry in self.entries.values_mut() {
            entry.enabled_for.remove(&player);
        }
    }

    /// Resource `name` stopped: its pages, its entries and what it changed go. It hears nothing.
    pub(in crate::world::gameui) fn stopped(&mut self, name: &str) {
        self.entries.retain(|_, entry| entry.resource != name);
        self.game.retain(|change| change.resource != name);
        let pages: Vec<u32> = self
            .pages
            .iter()
            .filter(|(_, kept)| kept.resource == name)
            .map(|(id, _)| *id)
            .collect();
        for page in pages {
            self.forget(page, None);
        }
    }

    /// Everything that is due: each connected game gets what changed for it.
    pub(in crate::world::gameui) fn maintain(&mut self, connected: &BTreeSet<u64>, now: Instant) {
        for player in connected {
            self.send_changes(*player, now);
        }
    }
}
