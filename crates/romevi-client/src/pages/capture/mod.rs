// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a recording of the player depends on beside their permission (`crate::pages::permissions`):
//! [`listed`] the recordings their launcher lists, [`sight`] whether they are at the game. Nothing in
//! the game shows a recording: the launcher asked them with these words, and lists the ones that run.

pub(crate) mod listed;
pub(crate) mod sight;
