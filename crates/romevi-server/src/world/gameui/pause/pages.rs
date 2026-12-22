// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What scripts do with pages: made, changed for everyone or for one player, closed, deleted.
use romevi_session::packet::ToClient;

use super::spec::{Change, Own, Page};
use super::{Fired, Kept, Pause, Refused, following};

impl Pause {
    /// A new page of `resource`: its id, or `'limit'` past `limits` (the server's, the
    /// resource's).
    pub(crate) fn create_page(
        &mut self,
        resource: &str,
        page: Page,
        limits: (usize, usize),
    ) -> Result<u32, Refused> {
        let mine = self
            .pages
            .values()
            .filter(|kept| kept.resource == resource)
            .count();
        if self.pages.len() >= limits.0 || mine >= limits.1 {
            return Err("limit");
        }
        let id = following(&mut self.next_page);
        let kept = Kept {
            resource: resource.to_owned(),
            page,
            own: Default::default(),
        };
        self.pages.insert(id, kept);
        Ok(id)
    }

    /// The page `id`, when it is `resource`'s.
    fn mine(&mut self, resource: &str, id: u32) -> Option<&mut Kept> {
        self.pages
            .get_mut(&id)
            .filter(|kept| kept.resource == resource)
    }

    /// Whether `resource` has a page `id`.
    pub(crate) fn has_page(&self, resource: &str, id: u32) -> bool {
        self.pages
            .get(&id)
            .is_some_and(|kept| kept.resource == resource)
    }

    /// The page is now `page`; false when it is gone. What players have of rows it no longer has
    /// goes.
    pub(crate) fn set_page(&mut self, resource: &str, id: u32, page: Page) -> bool {
        let Some(kept) = self.mine(resource, id) else {
            return false;
        };
        kept.page = page;
        for own in kept.own.values_mut() {
            own.changes.retain(|row, _| kept.page.row(row).is_some());
            own.values.retain(|row, _| kept.page.row(row).is_some());
        }
        self.changed(id, None);
        true
    }

    /// One player's own version of a row, or the row's own again (`None`); false when the page or
    /// the row is gone.
    pub(crate) fn set_row_for(
        &mut self,
        resource: &str,
        id: u32,
        player: u64,
        row: &str,
        change: Option<Change>,
    ) -> bool {
        let Some(kept) = self.mine(resource, id) else {
            return false;
        };
        if kept.page.row(row).is_none() {
            return false;
        }
        let own = kept.own.entry(player).or_default();
        match change {
            Some(change) => own.changes.insert(row.to_owned(), change),
            None => own.changes.remove(row),
        };
        self.changed(id, Some(player));
        true
    }

    /// A row's value for one player, or for everyone: then it is also what players start with,
    /// and what each had set is forgotten. False when the page or the row is gone.
    pub(crate) fn set_value(
        &mut self,
        resource: &str,
        id: u32,
        player: Option<u64>,
        row: &str,
        value: u8,
    ) -> bool {
        let Some(kept) = self.mine(resource, id) else {
            return false;
        };
        let Some(spec) = kept.page.row_mut(row) else {
            return false;
        };
        match player {
            Some(player) => {
                let own = kept.own.entry(player).or_default();
                own.values.insert(row.to_owned(), value);
            }
            None => {
                spec.value = value;
                for own in kept.own.values_mut() {
                    own.values.remove(row);
                }
            }
        }
        self.changed(id, player);
        true
    }

    /// A row's value as `player` has it.
    pub(crate) fn value(&self, id: u32, player: u64, row: &str) -> Option<u8> {
        let kept = self.pages.get(&id)?;
        let row = kept.page.row(row)?;
        let nothing = Own::default();
        Some(kept.own.get(&player).unwrap_or(&nothing).row(row).1)
    }

    /// The page changed, for one player or for all: the games that have it are due a new version.
    pub(super) fn changed(&mut self, id: u32, player: Option<u64>) {
        for (of, menu) in &mut self.players {
            if player.is_none_or(|player| player == *of)
                && let Some(held) = menu.held.get_mut(&id)
            {
                held.stale = true;
            }
        }
    }

    /// Delete page `id`: it leaves every game and every entry, and the resource hears `'deleted'`
    /// for whoever had it open.
    pub(crate) fn delete_page(&mut self, resource: &str, id: u32) -> bool {
        if !self.has_page(resource, id) {
            return false;
        }
        self.forget(id, Some("deleted"));
        true
    }

    /// Take page `id` away everywhere. `reason`: what the resource hears for the players who have
    /// it open, when it still hears.
    pub(super) fn forget(&mut self, id: u32, reason: Option<&'static str>) {
        self.pages.remove(&id);
        for entry in self.entries.values_mut() {
            entry.pages.retain(|page| *page != id);
        }
        for (player, menu) in &mut self.players {
            if menu.held.remove(&id).is_none() {
                continue;
            }
            self.out
                .push((*player, ToClient::UiPauseForget { page: id }));
            let was_open = menu.open.contains(&id);
            menu.open.retain(|open| *open != id);
            if let (true, Some(reason)) = (was_open, reason) {
                self.fired.push(Fired::Closed {
                    page: id,
                    player: *player,
                    reason,
                });
            }
        }
    }

    /// Close page `id` for `player` (everyone who has it open, when none): false when nobody
    /// asked about had it open.
    pub(crate) fn close_page(&mut self, resource: &str, player: Option<u64>, id: u32) -> bool {
        if !self.has_page(resource, id) {
            return false;
        }
        let mut players = self.open_for(id);
        players.retain(|open| player.is_none_or(|player| player == *open));
        for player in &players {
            self.out
                .push((*player, ToClient::UiPauseClose { page: id }));
            self.close_from(*player, id, "script");
        }
        !players.is_empty()
    }

    /// The players who have page `id` open.
    pub(crate) fn open_for(&self, id: u32) -> Vec<u64> {
        self.players
            .iter()
            .filter(|(_, menu)| menu.open.contains(&id))
            .map(|(player, _)| *player)
            .collect()
    }

    /// The page of `resource` on `player`'s screen.
    pub(crate) fn open_page_of(&self, resource: &str, player: u64) -> Option<u32> {
        let page = *self.players.get(&player)?.open.last()?;
        self.has_page(resource, page).then_some(page)
    }
}
