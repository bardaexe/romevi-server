// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a server records of a player ([`crate::record`]), each kind allowed on its own before the
//! player joins ([`crate::permission`]).

use serde::{Deserialize, Serialize};

/// What is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The player's microphone.
    Microphone,
    /// The game's picture.
    Screen,
}

impl Kind {
    /// Its name: the permission a manifest names, and what the launcher keeps an answer for.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Microphone => crate::permission::MICROPHONE,
            Kind::Screen => crate::permission::SCREEN,
        }
    }

    /// What a refusal calls it ([`crate::permission::Refusal::words`]).
    pub fn words(self) -> &'static str {
        match self {
            Kind::Microphone => "recording their microphone",
            Kind::Screen => "recording their game",
        }
    }
}
