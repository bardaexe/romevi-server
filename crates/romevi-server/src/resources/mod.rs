// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The script host: the resource service's thread (`service`), the host it owns (`host`), the
//! resources on disk (`catalog`), what it publishes for the console (`listing`), and the
//! server's half of the script API's classes.

mod api;
pub(crate) mod assets;
mod catalog;
mod data_shelf;
mod exchange;
#[cfg(test)]
mod exchange_tests;
pub(crate) mod figures;
mod gameui;
/// The asset tools of the program (`asset check`, `asset survey`).
pub use assets::tools as asset_tools;
pub use catalog::Assets;
#[cfg(test)]
mod bot_fight_tests;
mod entry;
#[cfg(test)]
mod examples_tests;
mod hooks;
mod host;
pub(crate) mod listing;
mod marks;
mod models;
mod particles;
#[cfg(test)]
mod player_list_tests;
pub(crate) use api::wardrobe::in_order;
pub(crate) use host::Outgoing;
mod probe;
pub(crate) mod profiling;
pub(crate) mod push_queue;
mod queue;
#[cfg(test)]
mod queue_tests;
pub(crate) mod recordings;
pub(crate) use probe::{surface, try_resources};
pub(crate) mod service;
pub(crate) use service::Service;
mod start;
#[cfg(test)]
mod streams_tests;
#[cfg(test)]
mod tests;
mod thread;

#[cfg(test)]
mod thread_tests;
#[cfg(test)]
mod voice_playback_tests;
#[cfg(test)]
mod voice_talking_tests;
