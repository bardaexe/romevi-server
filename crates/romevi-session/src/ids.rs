// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's number and a roster's entry.

use crate::Motion;

/// A player's number. The server hands it out; a game only reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(u64);

impl PlayerId {
    /// The player numbered `value`.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number itself.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The number in decimal, as it appears on the wire (`JOINED`, `STATE`).
impl std::fmt::Display for PlayerId {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}", self.0)
    }
}

/// One entry of a roster.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    /// The player's latest motion as the server keeps it. A roster read from `STATE` never has
    /// one: players' state travels in views.
    pub motion: Option<Motion>,
}
