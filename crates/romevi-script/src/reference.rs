// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the API reference (`crates/romevi-api`) reads of the runtime, as typed values: the
//! globals and classes scripts find (`crate::surface`'s probes) and the keys a manifest may
//! have, with what each takes. Nothing else uses it.

pub use crate::surface::{
    ClassRecord, Global, baseline_game, baseline_server, in_game, in_game_records,
};

/// What each key takes, and the limits of a manifest.
pub use crate::manifest::{List, MAX_ENTRIES, MAX_LISTED, MAX_TEXT, TAKES, Takes};

/// The keys a manifest may have.
pub const MANIFEST_KEYS: &[&str] = &crate::manifest::KEYS;
