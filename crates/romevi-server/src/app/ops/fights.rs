// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fight rules' setting (`world::fights` holds the rules and the orders, and the `World`
//! methods in `world::rules` judge a shot).
use crate::app::Hub;
use crate::world::fights;

impl Hub {
    /// The hit-rewind window: `hit_rewind_ms` (0 to 1000), 200 when not set.
    pub(crate) fn rewind_window(&self) -> u32 {
        self.convars
            .read()
            .ok()
            .and_then(|convars| convars.get("hit_rewind_ms")?.trim().parse::<u32>().ok())
            .map_or(fights::DEFAULT_REWIND_MS, |ms| {
                ms.min(fights::MAX_REWIND_MS)
            })
    }
}

#[cfg(test)]
mod tests;
