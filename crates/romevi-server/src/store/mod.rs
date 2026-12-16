// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps on disk: the profile store and its bans (`accounts`, `bans`) and the
//! resources' database (`scripts`), and the world file (`world`).
pub mod accounts;
pub(crate) mod bans;
pub(crate) mod scripts;
pub(crate) mod world;
