// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps on disk: the profile store, its bans and the names it gives out
//! (`accounts`, `bans`, `names`), the resources' database (`database`; `scripts` opens its SQLite
//! file, where `Storage` always is) and their own files
//! (`files`) and recordings (`recordings`), and the world file (`world`, and in it the players' persisted data, `player_data`,
//! the staff's notes on players, `staff`, the character attribute ranks resources set,
//! `attribute_ranks`, and the anti-cheat's flags, `flags`). `audit` is the file of who used the
//! console from elsewhere. `backups` keeps copies of the databases and the resources' files.
//!
//! Nobody who answers a player waits for the disk: what the profile store and the world file
//! hold is in memory, and changes are written behind it in order (`writer`, `profile_file`,
//! `world_file`).
pub mod accounts;
pub(crate) mod ammo;
pub(crate) mod attribute_ranks;
pub(crate) mod audit;
pub mod backups;
pub(crate) mod bans;
pub mod database;
pub(crate) mod files;
pub(crate) mod flags;
pub(crate) mod known_models;
pub mod names;
pub(crate) mod player_data;
pub(crate) mod profile_file;
pub(crate) mod recordings;
pub(crate) mod scripts;
pub(crate) mod staff;
pub(crate) mod world;
pub(crate) mod world_file;
pub(crate) mod writer;
