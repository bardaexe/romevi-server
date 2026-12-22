// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who a player is: sign-in (`auth`) and its tickets and tokens, player names (kept with the
//! profiles in `store::names`), the launcher's sign-in streams, moderation (kicks and bans),
//! the players connecting while resources decide (`arrivals`) and the profiles of a development
//! server's bots (`temporary`).
pub(crate) mod arrivals;
#[cfg(test)]
mod arrivals_tests;
pub mod auth;
pub(crate) mod launcher;
pub(crate) mod moderation;
pub use crate::store::names;
pub(crate) mod temporary;
pub mod ticket;
pub(crate) mod token;
