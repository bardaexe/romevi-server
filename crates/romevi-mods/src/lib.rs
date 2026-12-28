// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server mods, as the server, the framework and the launcher understand them alike: what a
//! package holds by its bytes ([`judge`]), which of its files are loaded ([`entries`]), the list a
//! server tells launchers ([`listing`]) and the portal's block list ([`blocked`]).
//!
//! Nothing here reads a disk or a network, runs anything or knows the game. The launcher carries
//! `judge` and the table `tests/packages.json` too: its own result counts for its player.

pub mod blocked;
pub mod entries;
pub mod judge;
pub mod listing;
pub mod manifest;

use sha2::{Digest, Sha256};

/// The digits of a SHA-256 in hex.
pub const SHA256_DIGITS: usize = 64;

/// SHA-256 of `bytes`, 64 lowercase hex digits.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `text` is a SHA-256 as [`sha256`] writes one.
pub fn is_sha256(text: &str) -> bool {
    text.len() == SHA256_DIGITS
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
