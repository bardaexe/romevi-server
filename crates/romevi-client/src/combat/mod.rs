// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fights in this game: the local player's shots and hits ([`hits`]), the server's fight orders
//! ([`fight`]), and explosions, projectiles and fire ([`blasts`]).

pub(crate) mod blasts;
pub(crate) mod fight;
pub(crate) mod hits;
