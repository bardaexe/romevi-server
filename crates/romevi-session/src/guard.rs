// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The anti-cheat's words on the game connection (protocol 39): `guard.note` from a player's PC
//! to the server, `guard.ask` the other way. Both are bytes the framework and the server carry
//! without reading, as base64 in their packets.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// The longest note or question, in bytes.
pub const MAX_NOTE: usize = 1024;
/// The most notes a game sends in a second, and the most questions the server passes on to it; the
/// server drops the rest.
pub const MAX_NOTES_PER_SECOND: usize = 4;
/// How often a game says again that a resource's natives go on having an effect
/// (`script.effect`).
pub const EFFECT_AGAIN: Duration = Duration::from_secs(1);
/// The most `script.effect` packets the server takes from a game in a second.
pub const MAX_EFFECTS_PER_SECOND: usize = 10;

/// `bytes` as a packet carries them; none when they are longer than [`MAX_NOTE`].
pub fn wrap(bytes: &[u8]) -> Option<String> {
    (bytes.len() <= MAX_NOTE).then(|| STANDARD.encode(bytes))
}

/// The bytes a packet carries; none when it is not base64 or longer than [`MAX_NOTE`].
pub fn unwrap(data: &str) -> Option<Vec<u8>> {
    // Refused before it is decoded: four characters carry three bytes.
    if data.len() > MAX_NOTE.div_ceil(3) * 4 {
        return None;
    }
    STANDARD
        .decode(data)
        .ok()
        .filter(|bytes| bytes.len() <= MAX_NOTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_comes_back_as_it_went_up_to_its_longest() {
        for bytes in [Vec::new(), vec![0, 255, 7], vec![9; MAX_NOTE]] {
            assert_eq!(unwrap(&wrap(&bytes).unwrap()), Some(bytes));
        }
        assert_eq!(wrap(&[0; MAX_NOTE + 1]), None);
    }

    #[test]
    fn what_is_too_long_or_not_base64_is_refused() {
        assert_eq!(unwrap(&STANDARD.encode([0; MAX_NOTE + 1])), None);
        assert_eq!(unwrap(&"A".repeat(MAX_NOTE * 2)), None);
        assert_eq!(unwrap("not base64!"), None);
    }
}
