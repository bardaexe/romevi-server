// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The ROME VI portal: the license lease that lets this server run and puts it in the server
//! list, the assets assigned to it, and the occlusion map ROME VI publishes.
//!
//! A license key runs one server at a time. On start the server opens a lease with a random
//! instance id, renews it every `heartbeat_seconds` with its player count, and releases it on
//! shutdown. A lease that is not renewed expires after `lease_seconds`; a server that loses its
//! lease to another instance stops. Assets are checked against their SHA-256 and unpacked in
//! memory; they are never written to disk.
mod assets;
mod client;
pub(crate) mod lease;
mod occlusion;
pub mod players;
pub(crate) mod profiles;
mod reach;

pub use assets::load_assets;
pub(crate) use client::hex;
pub use client::{AssignedAsset, Portal, PortalError, Reached, Report};
pub use lease::{Lease, honours_relays, open_lease};
pub use occlusion::PublishedMap;
pub use reach::PUNCH_WAIT;

#[cfg(test)]
mod tests;
