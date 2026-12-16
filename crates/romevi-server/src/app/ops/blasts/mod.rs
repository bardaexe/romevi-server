// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The blast referee's time (`world::blasts` holds the rules and the orders, and the `World`
//! methods in `world::rules::blasts` judge a claim and carry out a resource's order).
use crate::app::Hub;
use crate::world::rules::blasts::Timing;

impl Hub {
    /// When a blast is judged: now, and the hit-rewind window a burn's history is read with.
    pub(crate) fn blast_timing(&self) -> Timing {
        Timing {
            moment: self.moment(),
            window: self.rewind_window(),
        }
    }
}

#[cfg(test)]
mod tests;
