// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's help box while the switcher is up: which buttons move, choose and close. The story says it
//! the same way. Each button is named by its action, so the game shows the player's own. (The game's button
//! prompts would stand on the tiles, in the same corner.)

use std::time::Instant;

use crate::game::Game;
use crate::gameui::notices::{Live, Notices};

/// The kind of notice that is the help box.
const HELP_BOX: &str = "tip";
/// How long it stays at most, in seconds: it goes with the switcher.
const LONGEST: f32 = 30.0;

/// The key is held: letting go chooses.
const HELD: &str = "Press ~INPUT_SWITCH_CHARACTER~ for the next character and let go to choose.";
/// It stays by itself: a choice and the way out have buttons.
const STAYS: &str = "Press ~INPUT_SWITCH_CHARACTER~ for the next character, ~INPUT_GAME_MENU_ACCEPT~ to choose \
                     and ~INPUT_GAME_MENU_CANCEL~ to close.";
/// The same with nobody to move to.
const STAYS_ALONE: &str =
    "Press ~INPUT_GAME_MENU_ACCEPT~ to choose and ~INPUT_GAME_MENU_CANCEL~ to close.";

/// The words for a switcher with `more` than one character, its key `held` or not.
pub(super) fn words(more: bool, held: bool) -> Option<&'static str> {
    match (held, more) {
        (true, true) => Some(HELD),
        (true, false) => None,
        (false, true) => Some(STAYS),
        (false, false) => Some(STAYS_ALONE),
    }
}

/// The help box that is up.
#[derive(Default)]
pub(super) struct Help {
    shown: Option<&'static str>,
    notices: Notices,
}

impl Help {
    /// These words are up from now, or none.
    pub(super) fn show(&mut self, game: &Game, words: Option<&'static str>, now: Instant) {
        let mut feed = Live(game);
        if self.shown != words {
            self.shown = words;
            self.notices.clear(&mut feed, None);
            if let Some(words) = words {
                let words = ("", words);
                self.notices.show(&mut feed, HELP_BOX, words, Some(LONGEST));
            }
        }
        self.notices.step(&mut feed, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_help_names_what_the_buttons_do_and_never_the_key_that_opened_it() {
        for (more, held) in [(true, true), (true, false), (false, false)] {
            let words = words(more, held).unwrap();
            assert!(!words.contains("SHOW_SWITCH"), "{words}");
            assert_eq!(words.contains("~INPUT_SWITCH_CHARACTER~"), more);
            assert_eq!(words.contains("~INPUT_GAME_MENU_ACCEPT~"), !held);
        }
        assert_eq!(words(false, true), None, "nothing to press");
    }
}
