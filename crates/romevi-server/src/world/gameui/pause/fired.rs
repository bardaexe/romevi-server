// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources hear of the pause menu, as the hooks' ids and arguments.
use serde_json::{Value, json};

/// What resources are to hear.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fired {
    /// `PausePage.OnSelected(page, player, selection)`: `index` from 1, of the rows sent.
    Selected {
        page: u32,
        player: u64,
        row: String,
        index: u32,
    },
    /// `PausePage.OnChanged(page, player, change)`.
    Changed {
        page: u32,
        player: u64,
        row: String,
        value: u8,
        previous: u8,
    },
    /// `PausePage.OnOpened(page, player)`.
    Opened { page: u32, player: u64 },
    /// `PausePage.OnClosed(page, player, reason)`.
    Closed {
        page: u32,
        player: u64,
        reason: &'static str,
    },
}

impl Fired {
    /// The hook's id and its arguments, as `Runtime::fire` takes them.
    pub(crate) fn hook(&self) -> (&'static str, Vec<Value>) {
        match self {
            Self::Selected {
                page,
                player,
                row,
                index,
            } => (
                "PausePage.OnSelected",
                vec![json!(page), json!(player), json!(row), json!(index)],
            ),
            Self::Changed {
                page,
                player,
                row,
                value,
                previous,
            } => (
                "PausePage.OnChanged",
                vec![
                    json!(page),
                    json!(player),
                    json!(row),
                    json!(value),
                    json!(previous),
                ],
            ),
            Self::Opened { page, player } => {
                ("PausePage.OnOpened", vec![json!(page), json!(player)])
            }
            Self::Closed {
                page,
                player,
                reason,
            } => (
                "PausePage.OnClosed",
                vec![json!(page), json!(player), json!(reason)],
            ),
        }
    }
}
