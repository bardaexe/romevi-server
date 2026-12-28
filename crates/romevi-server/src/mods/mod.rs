// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server mods: the owner picks mods in `mods.toml`, and every player on the server has exactly
//! those. [`desk`] fetches, checks and keeps them ([`places`], [`web`], [`store`], [`lock`]);
//! [`set`] is what the server hands out and tells launchers; [`board`] is what its threads share.
//! What a package is, its bytes say (`romevi_mods::judge`), never its source or its owner.

pub(crate) mod blocklist;
pub(crate) mod board;
pub(crate) mod desk;
mod license;
pub(crate) mod lock;
pub(crate) mod places;
pub(crate) mod set;
pub(crate) mod settings;
pub(crate) mod source;
pub(crate) mod store;
pub mod tool;
pub(crate) mod web;

#[cfg(test)]
mod tests;

pub(crate) use board::Board;
pub(crate) use set::Set;

/// The wall clock in whole Unix seconds; 0 before 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
