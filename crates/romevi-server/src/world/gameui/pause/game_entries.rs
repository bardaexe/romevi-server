// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources change of the game's own entries: hidden, or with other words. Only the few a
//! player can do without ([`wire::GAME_ENTRIES`]); each game checks the name again.
use romevi_session::gameui::pause::{self as wire, clean};

use super::{GameChange, Pause, Refused};

impl Pause {
    /// Change one of the game's own entries for everyone, as `resource`'s: the later change wins,
    /// and one that changes nothing takes the resource's back.
    /// `'protected'` for one nobody may change, `'unknown'` for no entry of the game.
    pub(crate) fn set_game_entry(
        &mut self,
        resource: &str,
        entry: wire::GameEntry,
    ) -> Result<(), Refused> {
        let name = entry.name.as_str();
        if wire::PROTECTED_ENTRIES.contains(&name) {
            return Err("protected");
        }
        if !wire::GAME_ENTRIES.contains(&name) {
            return Err("unknown");
        }
        self.game
            .retain(|change| change.resource != resource || change.entry.name != name);
        let label = entry
            .label
            .map(|label| clean(&label, wire::MAX_TITLE))
            .filter(|label| !label.trim().is_empty());
        if entry.hidden || label.is_some() {
            self.game.push(GameChange {
                resource: resource.to_owned(),
                entry: wire::GameEntry { label, ..entry },
            });
        }
        Ok(())
    }

    /// What is in force for one of the game's own entries, when something is.
    pub(crate) fn game_entry(&self, name: &str) -> Option<&wire::GameEntry> {
        self.game
            .iter()
            .rev()
            .map(|change| &change.entry)
            .find(|entry| entry.name == name)
    }

    /// Give back everything `resource` changed; whether there was anything.
    pub(crate) fn reset_game_entries(&mut self, resource: &str) -> bool {
        let before = self.game.len();
        self.game.retain(|change| change.resource != resource);
        self.game.len() != before
    }

    /// Everything in force, by name.
    pub(super) fn game_entries(&self) -> Vec<wire::GameEntry> {
        wire::GAME_ENTRIES
            .iter()
            .filter_map(|name| self.game_entry(name).cloned())
            .collect()
    }
}
