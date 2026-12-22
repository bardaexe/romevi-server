// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A flag on its way to the resources and to what the owner set for it.
use romevi_guard_api::signal::Category;

use super::flags::{State, Who, category_word};
use super::settings::Action;

/// A flag to act on: told to the resources when it `rose`, then dealt with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flagged {
    /// The player's seat; they may have left it.
    pub(crate) seat: u64,
    pub(crate) who: Who,
    pub(crate) category: Category,
    pub(crate) state: State,
    pub(crate) rose: bool,
    pub(crate) action: Option<Action>,
}

impl Flagged {
    /// The flag in words, for the log and a ban's record: what an owner sees of it.
    pub(crate) fn words(&self) -> String {
        format!(
            "anti-cheat flag {}, {}",
            category_word(self.category),
            self.state.word()
        )
    }
}
