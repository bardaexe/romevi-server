// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server mods: the owner picks mods in `mods.toml`, and every player on the server has exactly
//! those. The file is read at start, and nothing changes while the server runs. [`desk`] fetches,
//! checks and keeps them ([`places`], [`web`], [`store`], [`lock`]); [`newer`] looks for newer
//! versions, of which the owner is told; [`set`] is what the server hands out and tells launchers; [`board`] is what its threads share.
//! What a package is, its bytes say (`romevi_mods::judge`), never its source or its owner.

pub(crate) mod blocklist;
pub(crate) mod board;
pub mod check;
pub(crate) mod desk;
pub mod keys;
mod license;
pub(crate) mod lock;
pub(crate) mod newer;
pub(crate) mod places;
pub(crate) mod set;
pub(crate) mod settings;
pub(crate) mod source;
pub(crate) mod store;
mod viper_mods;
pub(crate) mod web;

#[cfg(test)]
mod tests;

pub(crate) use board::Board;
pub(crate) use set::Set;
