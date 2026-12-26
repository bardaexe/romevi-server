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
//! With no version there it brings one from the portal while the game runs without ROME VI: the feed
//! ([`feed`], and `http.rs`), the package ([`fetch`], [`unpack`]), its place in the home ([`install`]),
//! and what the player reads ([`words`], in a small window). `update.rs` says when.
//!
//! Anything missing, unsigned or unknown leaves it idle: the game runs as if no mod were there, and
//! `mod.log` in ROME VI's home says why.

mod address;
mod feed;
mod fetch;
mod home;
mod install;
mod manifest;
mod package;
mod unpack;
mod words;

#[cfg(all(windows, target_arch = "x86_64"))]
mod hold;
#[cfg(all(windows, target_arch = "x86_64"))]
mod http;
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
#[cfg(all(windows, target_arch = "x86_64"))]
mod update;
