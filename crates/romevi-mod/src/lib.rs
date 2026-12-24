// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `romevi.dll`: the only file ROME VI puts in another game runtime's `mods` folder
//! (`docs/design/ROMEVI-MOD.md`). It never changes with ROME VI's versions. The runtime loads it
//! before the title; it starts one thread and does nothing else under the loader's lock, but hold a
//! title that is mapped already ([`hold`]). That
//! thread finds the newest complete version in ROME VI's home ([`home`]), checks its files against
//! the signed manifest ([`manifest`], [`package`]), loads the framework from it and tells it to
//! host itself ([`start`]).
//!
//! Anything missing, unsigned or unknown leaves it idle: the game runs as if no mod were there, and
//! `mod.log` in ROME VI's home says why.

mod home;
mod manifest;
mod package;

#[cfg(all(windows, target_arch = "x86_64"))]
mod hold;
#[cfg(all(windows, target_arch = "x86_64"))]
mod log;
#[cfg(all(windows, target_arch = "x86_64"))]
mod os;
#[cfg(all(windows, target_arch = "x86_64"))]
mod start;
