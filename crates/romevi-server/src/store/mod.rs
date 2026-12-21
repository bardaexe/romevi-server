// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps on disk: the profile store, its bans and the names it gives out
//! (`accounts`, `bans`, `names`), the resources' database (`scripts`) and their own files
//! (`files`), and the world file (`world`, and the players' persisted data in it, `player_data`).
pub mod accounts;
pub(crate) mod bans;
pub(crate) mod files;
pub mod names;
pub(crate) mod player_data;
pub(crate) mod scripts;
pub(crate) mod world;
