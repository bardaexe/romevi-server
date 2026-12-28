// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the framework stands on: the environment it reads, the save scope, `framework.log` and
//! the flight recorder beside it, ending the game on purpose, the link to the launcher, and the pipe to the anti-cheat. Uses
//! nothing else of the crate.

pub(crate) mod companion;
pub(crate) mod fatal;
pub(crate) mod features;
pub(crate) mod guard;
pub(crate) mod host;
pub(crate) mod join;
pub mod launcher;
mod launcher_stream;
pub(crate) mod log;
pub(crate) mod model_screen;
pub(crate) mod parts_off;
pub(crate) mod phone_apps;
pub(crate) mod phone_screen;
pub(crate) mod radio;
pub(crate) mod recorder;
pub(crate) mod recycle;
pub(crate) mod self_check;
pub(crate) mod server_watch;
pub mod session;
pub mod settings;
pub(crate) mod shared_world;
pub(crate) mod sky;
pub mod storage;
pub(crate) mod target;
pub(crate) mod telemetry;
