// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps on disk: the profile store, its bans and the names it gives out
//! (`accounts`, `bans`, `names`), the resources' database (`scripts`) and their own files
//! (`files`) and recordings (`recordings`), and the world file (`world`, and in it the players' persisted data, `player_data`,
//! the character attribute ranks resources set, `attribute_ranks`, and the anti-cheat's flags,
//! `flags`).
pub mod accounts;
pub(crate) mod ammo;
pub(crate) mod attribute_ranks;
pub(crate) mod bans;
pub(crate) mod files;
pub(crate) mod flags;
pub(crate) mod known_models;
pub mod names;
pub(crate) mod player_data;
pub(crate) mod recordings;
pub(crate) mod scripts;
pub(crate) mod world;
