// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The script host: the resource service's thread (`service`), the host it owns (`host`), the
//! resources on disk (`catalog`), what it publishes for the console (`listing`), and the
//! server's half of the script API's classes.

mod api;
mod catalog;
mod exchange;
mod gameui;
pub use catalog::Assets;
mod entry;
#[cfg(test)]
mod examples_tests;
mod hooks;
mod host;
pub(crate) mod listing;
pub(crate) use host::Outgoing;
mod probe;
pub(crate) use probe::{surface, try_resources};
mod service;
pub(crate) use service::Service;
mod start;
#[cfg(test)]
mod streams_tests;
#[cfg(test)]
mod tests;
mod thread;

/// The events the script host raises or hears by name (the world's are `world::EVENTS`): the
/// reference lists them (`crate::reference::events`).
pub(crate) const EVENTS: &[&str] = &[
    entry::SPAWN,
    entry::SPAWNED,
    entry::PLAYER_SPAWNED,
    host::TELEPORT,
    api::player::GIVE_WEAPON,
    api::player::ARMOUR,
];
#[cfg(test)]
mod thread_tests;
