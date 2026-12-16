// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The in-game ROME VI client. The game runtime loads this DLL (`ROMEVI_CLIENT_DLL`), tells it the
//! save scope (`romevi_storage_context_v1`) and calls `romevi_attach_host_v1` before the game starts.
pub use romevi_abi as abi;
pub mod attach;
mod blasts;
mod census;
pub mod compose;
mod features;
mod fight;
mod hits;
mod indoors;
mod ingame;
mod local;
mod natives;
mod notice;
pub mod nui;
mod objects;
mod others;
mod pages;
mod peds;
mod places;
pub mod platform;
mod profile_prompt;
mod prompts;
mod reconnect;
mod scripts;
pub mod session;
mod streets;
mod telemetry;
mod ui;
mod vehicles;
mod world;

// The public paths of the modules that moved into `platform`.
pub use platform::{launcher, settings, storage};
