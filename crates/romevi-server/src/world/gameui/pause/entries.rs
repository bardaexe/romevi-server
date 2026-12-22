// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' entries: which of them a player sees, and where.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::gameui::pause::{self as wire, clean};

use super::{Pause, Refused, following};

/// What no entry's label may start with, whatever the case: a page is a resource's, never the
/// platform's own.
const RESERVED: &str = "rome vi";

/// An entry of a resource.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    pub resource: String,
    pub label: String,
    /// Its pages, a tab each.
    pub pages: Vec<u32>,
    pub enabled: bool,
    /// Overrides of `enabled`, by player.
    pub enabled_for: BTreeMap<u64, bool>,
    /// Only these players see it; everyone when none.
    pub visible_to: Option<BTreeSet<u64>>,
    /// Always tabs of the game's Settings, never a row of the first list.
    pub in_settings: bool,
}

impl Entry {
    /// Whether everyone sees it.
    fn public(&self) -> bool {
        self.enabled && self.visible_to.is_none()
    }

    fn seen_by(&self, player: u64) -> bool {
        self.visible_to
            .as_ref()
            .is_none_or(|players| players.contains(&player))
            && self
                .enabled_for
                .get(&player)
                .copied()
                .unwrap_or(self.enabled)
    }
}

/// Whether a label is one an entry may have.
fn allowed(label: &str) -> bool {
    let label = clean(label, wire::MAX_TITLE).trim().to_lowercase();
    !label.is_empty() && !label.starts_with(RESERVED)
}

impl Pause {
    /// A new entry: its id. `'invalid'` for a label no entry may have, `'limit'` when as many
    /// entries as a game shows are visible to everyone already and this one would be too.
    pub(crate) fn create_entry(&mut self, entry: Entry) -> Result<u32, Refused> {
        if !allowed(&entry.label) {
            return Err("invalid");
        }
        let public = self.entries.values().filter(|entry| entry.public()).count();
        if entry.public() && public >= wire::MAX_ENTRIES {
            return Err("limit");
        }
        let id = following(&mut self.next_entry);
        self.entries.insert(id, entry);
        Ok(id)
    }

    /// The entry `id`, when it is `resource`'s.
    fn my_entry(&mut self, resource: &str, id: u32) -> Option<&mut Entry> {
        self.entries
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
    }

    /// Change entry `id` of its resource (the overrides stay). `'gone'`, `'invalid'`.
    pub(crate) fn set_entry(&mut self, id: u32, entry: Entry) -> Result<(), Refused> {
        let kept = self.my_entry(&entry.resource, id).ok_or("gone")?;
        if !allowed(&entry.label) {
            return Err("invalid");
        }
        let enabled_for = std::mem::take(&mut kept.enabled_for);
        *kept = Entry {
            enabled_for,
            ..entry
        };
        Ok(())
    }

    /// Show entry `id` to one player, or hide it from them, whatever it says itself; `None` takes
    /// that off. False when it is gone.
    pub(crate) fn enable_entry_for(
        &mut self,
        resource: &str,
        id: u32,
        player: u64,
        enabled: Option<bool>,
    ) -> bool {
        let Some(entry) = self.my_entry(resource, id) else {
            return false;
        };
        match enabled {
            Some(enabled) => entry.enabled_for.insert(player, enabled),
            None => entry.enabled_for.remove(&player),
        };
        true
    }

    /// Delete entry `id`; its pages stay, shown to nobody.
    pub(crate) fn delete_entry(&mut self, resource: &str, id: u32) -> bool {
        self.my_entry(resource, id).is_some() && self.entries.remove(&id).is_some()
    }

    /// The entries `player` sees, the oldest first, as their game is sent them.
    pub(super) fn entries_for(&self, player: u64) -> Vec<wire::Entry> {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.seen_by(player) && !entry.pages.is_empty())
            .take(wire::MAX_ENTRIES)
            .map(|(id, entry)| wire::Entry {
                id: *id,
                label: clean(&entry.label, wire::MAX_TITLE),
                pages: entry.pages.iter().take(wire::MAX_TABS).copied().collect(),
                in_settings: entry.in_settings,
            })
            .collect()
    }

    /// Where `player` sees entry `id`: `'list'`, `'settings'`, or why nowhere.
    pub(crate) fn placement(&self, player: u64, id: u32) -> Result<&'static str, Refused> {
        let entry = self.entries.get(&id).ok_or("gone")?;
        let support = self.support(player);
        if !support.pages {
            return Err("unsupported");
        }
        let shown = self.entries_for(player);
        if shown.iter().all(|shown| shown.id != id) {
            return Err("hidden");
        }
        Ok(if support.entries && !entry.in_settings {
            "list"
        } else {
            "settings"
        })
    }
}
