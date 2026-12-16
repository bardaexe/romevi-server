// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The script host: the resource service's thread (`service`), the host it owns (`host`), the
//! resources on disk (`catalog`), and the server's half of the script API's classes.

mod buckets;
mod catalog;
mod exchange;
pub use catalog::Assets;
mod entity_api;
#[cfg(test)]
mod entity_tests;
mod entry;
#[cfg(test)]
mod examples_tests;
mod host;
pub(crate) use host::Outgoing;
mod players;
mod probe;
pub(crate) use probe::{surface, try_resources};
mod service;
pub(crate) use service::Service;
mod start;
mod storage;
#[cfg(test)]
mod streams_tests;
#[cfg(test)]
mod tests;
mod thread;
mod ui_api;
#[cfg(test)]
mod ui_tests;
