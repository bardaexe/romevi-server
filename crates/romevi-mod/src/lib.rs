// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `romevi.dll`: the only file ROME VI puts in another game runtime's `mods` folder
//! (`docs/design/ROMEVI-MOD.md`). It never changes with ROME VI's versions. The runtime loads it
//! before the title; it starts one thread and does nothing else under the loader's lock, but hold a
//! title that is mapped already ([`hold`]). That thread gets the version to run, checked against the
//! list of its files ([`package`]), loads the framework from it and tells it to host itself ([`start`]).
//!
//! Where the version comes from is decided as this is built, by the feature `updater`:
//!
//! - **with it** (as always, but for the build below): the newest complete one in ROME VI's home
//!   ([`home`], [`versions`], [`installed`]), by its signed manifest ([`manifest`]). With none there it
//!   brings one from the portal while the game runs without ROME VI: the feed ([`feed`], and `http.rs`),
//!   the package ([`fetch`], [`unpack`]), its place in the home ([`install`]), and what the player reads
//!   ([`words`], in a small window). `update.rs` says when.
//! - **without it** (`packaged.rs`): the one that was packed with this DLL and lies beside it. This build
//!   has no code to download, repair or replace anything and none to start a program. It is for Vice
//!   Mods, which brings new versions itself, and answers that site's loader (`vice_mods.rs`).
//!
//! Anything missing, unsigned or unknown leaves it idle: the game runs as if no mod were there, and
//! `mod.log` in ROME VI's home says why.

mod home;
mod package;
mod words;

#[cfg(all(windows, target_arch = "x86_64"))]
mod hold;
#[cfg(all(windows, target_arch = "x86_64"))]
mod join;
#[cfg(all(windows, target_arch = "x86_64"))]
mod log;
#[cfg(all(windows, target_arch = "x86_64"))]
mod notice;
#[cfg(all(windows, target_arch = "x86_64"))]
mod os;
#[cfg(all(windows, target_arch = "x86_64"))]
mod start;

#[cfg(feature = "updater")]
mod address;
#[cfg(feature = "updater")]
mod feed;
#[cfg(feature = "updater")]
mod fetch;
#[cfg(feature = "updater")]
mod install;
#[cfg(feature = "updater")]
mod installed;
#[cfg(feature = "updater")]
mod manifest;
#[cfg(feature = "updater")]
mod unpack;
#[cfg(feature = "updater")]
mod versions;

#[cfg(all(feature = "updater", windows, target_arch = "x86_64"))]
mod http;
#[cfg(all(feature = "updater", windows, target_arch = "x86_64"))]
mod os_updater;
#[cfg(all(feature = "updater", windows, target_arch = "x86_64"))]
mod update;

#[cfg(all(not(feature = "updater"), windows, target_arch = "x86_64"))]
mod packaged;
#[cfg(not(feature = "updater"))]
mod vice_mods;
