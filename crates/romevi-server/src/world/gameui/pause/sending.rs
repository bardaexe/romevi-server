// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each game is sent: the pages of the entries its player sees, ahead of time, and each new
//! version of one, at most four a second.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_session::packet::ToClient;

use super::super::view::View;
use super::spec::{Own, sent};
use super::{Held, OPEN_AFTER_BACK, OPEN_GAP, Pause, Refused, SEND_GAP, following};

impl Pause {
    /// Send `player`'s game what changed for it.
    pub(super) fn send_changes(&mut self, player: u64, now: Instant) {
        let support = self.support(player);
        let mut entries = self.entries_for(player);
        if !support.pages {
            entries.clear();
        }
        let mut game = self.game_entries();
        if !support.game_entries {
            game.clear();
        }
        let tabs: BTreeSet<u32> = entries
            .iter()
            .flat_map(|entry| entry.pages.iter().copied())
            .collect();
        self.drop_tabs(player, &tabs);
        for page in self.due(player, &tabs, now) {
            self.send_page(player, page, None, now);
        }
        let Some(menu) = self.players.get_mut(&player) else {
            return;
        };
        for (page, held) in &mut menu.held {
            held.tab = tabs.contains(page);
        }
        // After the pages, so the game has what the entries name.
        if menu.entries != entries || menu.game != game {
            menu.entries.clone_from(&entries);
            menu.game.clone_from(&game);
            self.out
                .push((player, ToClient::UiPauseEntries { entries, game }));
        }
    }

    /// The pages that are no longer of an entry of theirs are taken from the game, unless one was
    /// opened from a row of another page.
    fn drop_tabs(&mut self, player: u64, tabs: &BTreeSet<u32>) {
        let Some(menu) = self.players.get(&player) else {
            return;
        };
        let lost: Vec<u32> = menu
            .held
            .iter()
            .filter(|(page, held)| held.tab && held.within.is_none() && !tabs.contains(page))
            .map(|(page, _)| *page)
            .collect();
        for page in lost {
            self.close_from(player, page, "script");
            if let Some(menu) = self.players.get_mut(&player) {
                menu.held.remove(&page);
            }
            self.out.push((player, ToClient::UiPauseForget { page }));
        }
    }

    /// The pages `player`'s game is due: ones it does not have yet, and ones that changed, long
    /// enough after they were last sent.
    fn due(&self, player: u64, tabs: &BTreeSet<u32>, now: Instant) -> Vec<u32> {
        let Some(menu) = self.players.get(&player) else {
            return Vec::new();
        };
        let changed = menu
            .held
            .iter()
            .filter(|(_, held)| held.stale && now.saturating_duration_since(held.sent) >= SEND_GAP)
            .map(|(page, _)| *page);
        tabs.iter()
            .copied()
            .filter(|page| !menu.held.contains_key(page))
            .chain(changed)
            .collect()
    }

    /// Send page `id` as `player` sees it, with a new serial. `tab`: shown now in that tab.
    pub(super) fn send_page(&mut self, player: u64, id: u32, tab: Option<u32>, now: Instant) {
        let (Some(kept), Some(menu)) = (self.pages.get(&id), self.players.get_mut(&player)) else {
            return;
        };
        let nothing = Own::default();
        let (mut page, rows) = sent(id, &kept.page, kept.own.get(&player).unwrap_or(&nothing));
        page.serial = following(&mut self.next_serial);
        page.tab = tab;
        let before = menu.held.remove(&id);
        let held = Held {
            serial: page.serial,
            rows,
            sent: now,
            stale: false,
            tab: before.as_ref().is_some_and(|held| held.tab),
            within: tab.or(before.and_then(|held| held.within)),
        };
        menu.held.insert(id, held);
        self.out.push((player, ToClient::UiPausePage(page)));
    }

    /// Ask `player`'s game to open its menu on page `id` (`page:Open`). `'gone'`,
    /// `'not-spawned'`, `'unsupported'`, `'not-shown'` when no entry of theirs has the page, `'limit'` when a
    /// script asked too short a while ago, or the player just backed out of what one opened.
    pub(crate) fn open_page(
        &mut self,
        resource: &str,
        view: &dyn View,
        player: u64,
        id: u32,
        now: Instant,
    ) -> Result<(), Refused> {
        let seen = view.player(player).ok_or("gone")?;
        if !self.has_page(resource, id) {
            return Err("gone");
        }
        if !seen.spawned {
            return Err("not-spawned");
        }
        let support = self.support(player);
        if !support.pages || !support.open {
            return Err("unsupported");
        }
        self.send_changes(player, now);
        let menu = self.players.get_mut(&player).ok_or("gone")?;
        let serial = menu
            .held
            .get(&id)
            .filter(|held| held.tab)
            .map(|held| held.serial)
            .ok_or("not-shown")?;
        let lately = |since: Option<Instant>, gap: Duration| {
            since.is_some_and(|since| now.saturating_duration_since(since) < gap)
        };
        if lately(menu.asked, OPEN_GAP) || lately(menu.backed_out, OPEN_AFTER_BACK) {
            return Err("limit");
        }
        menu.asked = Some(now);
        menu.scripted = Some(id);
        self.out
            .push((player, ToClient::UiPauseOpen { page: id, serial }));
        Ok(())
    }
}
