// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The presence the resources set per player, handed to the leases.

use super::Host;
use std::collections::BTreeMap;

impl Host {
    /// Hands the players' Discord presence to the launcher leases (identity/launcher) on change.
    pub(super) fn publish_presence(&mut self) {
        let now: BTreeMap<u64, serde_json::Value> = self
            .players
            .keys()
            .filter_map(|id| Some((*id, self.runtime.presence(*id)?.to_json())))
            .collect();
        if now == self.presence {
            return;
        }
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade)
            && let Ok(mut board) = shared.presence.lock()
        {
            board.clone_from(&now);
        }
        self.presence = now;
    }

    /// The Discord presence the leases are handed now, by player.
    #[cfg(test)]
    pub fn presence(&self) -> &BTreeMap<u64, serde_json::Value> {
        &self.presence
    }
}
