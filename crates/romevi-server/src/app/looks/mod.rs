// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Looks, the hub's side (`world::looks` holds the rules): the looks kept for portal accounts in
//! the server's database (`store`), and the console's `look_clear` (`command`).
mod command;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use command::command;
pub(crate) use store::Store;

use crate::app::Hub;

impl Hub {
    /// The kept looks. A server given no world file keeps them in memory.
    pub(crate) fn looks(&self) -> &Store {
        self.looks.get_or_init(|| {
            Store::memory().unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }
}
