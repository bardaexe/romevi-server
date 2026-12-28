// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The in-game ROME VI client. The game runtime loads this DLL (`ROMEVI_CLIENT_DLL`), tells it the
//! save scope (`romevi_storage_context_v1`) and calls `romevi_attach_host_v1` before the game starts.
//! In another runtime, ROME VI's mod (`crates/romevi-mod`) loads it and calls `romevi_selfhost_v1`:
//! it then hosts itself ([`selfhost`]).
pub use romevi_abi as abi;
mod assets;
pub mod attach;
mod capture;
mod combat;
mod frame;
mod game;
mod gameui;
mod gfx;
mod ingame;
mod mods;
mod natives;
mod net;
mod pages;
pub mod platform;
mod prompts;
pub mod selfhost;
mod voice;
mod world;

// The public paths of the modules that moved into `platform`.
pub use pages::{compose, host as nui};
pub use platform::{launcher, session, settings, storage};
