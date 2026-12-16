// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the API reference (`crates/romevi-api`) reads of the runtime, as typed values: the
//! globals and classes scripts find (`crate::surface`'s probes), the keys a manifest may have,
//! and the events the runtime raises by name. Nothing else uses it.

pub use crate::surface::{
    ClassRecord, Global, baseline_game, baseline_server, in_game, in_game_records,
};

/// The keys a manifest may have.
pub const MANIFEST_KEYS: &[&str] = &crate::manifest::KEYS;

/// The events the runtime raises by name: ROME VI's own in-game functions.
pub const EVENTS: &[&str] = &crate::ingame::BUILT_IN;
