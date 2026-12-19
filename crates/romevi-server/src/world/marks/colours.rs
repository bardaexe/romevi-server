// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's named colours scripts give by word.

use super::Problem;

/// The colours a marker takes: a script's word and the 32-bit hash of the game's own colour name
/// for it (`color_red`, `color_green`...), which the game's markers are drawn in. A colour of
/// one's own is not drawn by the game's markers.
const COLOURS: [(&str, u32); 5] = [
    ("red", 0x333F_C632),
    ("green", 0x30A7_7F66),
    ("blue", 0x20D8_288E),
    ("yellow", 0x9608_5F9C),
    ("white", 0x41DD_2EAF),
];

pub(crate) fn colour(word: &str) -> Result<u32, Problem> {
    COLOURS
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, hash)| *hash)
        .ok_or(Problem::State)
}

pub(crate) fn colour_word(hash: u32) -> &'static str {
    COLOURS
        .iter()
        .find(|(_, known)| *known == hash)
        .map_or("yellow", |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_colour_is_the_game_s_own_colour_name() {
        for (word, hash) in COLOURS {
            assert_eq!(
                romevi_natives::joaat(&format!("color_{word}")),
                hash,
                "{word}"
            );
            assert_eq!(colour(word), Ok(hash));
            assert_eq!(colour_word(hash), word);
        }
        assert_eq!(colour("pink"), Err(Problem::State));
    }
}
