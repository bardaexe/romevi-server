// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Assets a resource streams to players: the game's own file formats (texture dictionaries,
//! models, archetypes, clip dictionaries, metadata...) that a resource keeps in its `stream/`
//! folder or lists in `data_files`.
//!
//! The server checks each file when its resource starts ([`name`], [`header`], [`limits`]),
//! hashes it with BLAKE3 and describes every running resource's files in one [`AssetIndex`]. A
//! game asks for the index and the files on the files stream (`ASSETS`, `ASSET <hash> <offset>`:
//! [`crate::files`]), keeps them by hash, checks them again, and gives the game the kinds this
//! build registers ([`kind::EXTENSIONS`]). It tells the server how far it is ([`state::Report`],
//! the packet `assets.state`).

pub mod dds;
pub mod header;
mod index;
pub mod kind;
pub mod limits;
pub mod name;
pub mod state;

pub use index::{AssetFile, AssetIndex, ResourceAssets};
pub use kind::{Extension, Kind};

#[cfg(test)]
mod tests;
