// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The build's protocol as a mark in its bytes: `ROMEVI-SESSION-PROTOCOL=<VERSION>;`. The game's
//! framework DLL keeps [`PROTOCOL_MARK`] in its data (`romevi-client`, `attach/exports.rs`), so
//! the launcher can read which protocol a game client speaks from `romevi-client.dll` without
//! starting it, and tell the player before the game starts that a server cannot be joined.
//! An older build has no mark: the launcher takes its protocol as unknown.

use crate::VERSION;

/// What the mark starts with; the protocol follows.
pub const MARK_START: &str = "ROMEVI-SESSION-PROTOCOL=";
/// What ends the mark, after the protocol.
pub const MARK_END: &str = ";";
/// The mark's length in bytes.
pub const MARK_LENGTH: usize = MARK_START.len() + VERSION.len() + MARK_END.len();
/// The mark's bytes.
pub type Mark = [u8; MARK_LENGTH];
/// `ROMEVI-SESSION-PROTOCOL=<VERSION>;`, made from [`VERSION`] when the crate is compiled.
pub const PROTOCOL_MARK: Mark = mark();

const fn mark() -> Mark {
    let parts = [
        MARK_START.as_bytes(),
        VERSION.as_bytes(),
        MARK_END.as_bytes(),
    ];
    let mut mark = [0u8; MARK_LENGTH];
    let mut at = 0;
    let mut part = 0;
    while part < parts.len() {
        let bytes = parts[part];
        let mut index = 0;
        while index < bytes.len() {
            mark[at] = bytes[index];
            at += 1;
            index += 1;
        }
        part += 1;
    }
    mark
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_carries_the_version() {
        assert_eq!(
            std::str::from_utf8(&PROTOCOL_MARK).unwrap(),
            format!("ROMEVI-SESSION-PROTOCOL={VERSION};")
        );
    }
}
