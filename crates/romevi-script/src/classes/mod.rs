// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Rust side of the API's classes: installing them in a resource's Lua state, the threads
//! and timers they run on, and one file per class that has Rust, named as the class
//! (`api/<class>.lua`).

pub(crate) mod area;
pub(crate) mod command;
pub mod discord;
mod event;
pub(crate) mod exports;
pub(crate) mod http;
mod ingamefunction;
mod install;
pub(crate) mod map;
pub(crate) mod natives;
pub(crate) mod nui;
pub(crate) mod photo;
pub(crate) mod player;
pub mod profile;
pub(crate) mod recording;
pub(crate) mod resource;
mod server;
#[cfg(test)]
mod tests;
mod threads;
mod timers;
pub(crate) mod vehicle;
pub(crate) mod world;

// The API's Lua files (`API_FILES`), listed by `build.rs`.
include!(concat!(env!("OUT_DIR"), "/api_files.rs"));

pub use event::Said;
pub(crate) use event::*;
pub(crate) use ingamefunction::*;
pub use install::*;
use server::*;
pub(crate) use threads::*;
pub(crate) use timers::*;
