// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fights in this game: the local player's shots and hits ([`hits`]), the server's fight orders
//! ([`fight`]) and how a damage order is shown ([`shown`]), and explosions, projectiles and fire
//! ([`blasts`]), the player's ammunition, which the server holds ([`ammo`]), and when the
//! player's hits are marked at the crosshair ([`markers`]).

pub(crate) mod aim;
#[cfg(test)]
mod aim_tests;
pub(crate) mod ammo;
pub(crate) mod blasts;
pub(crate) mod fight;
pub(crate) mod hits;
pub(crate) mod leave;
mod markers;
mod shown;
