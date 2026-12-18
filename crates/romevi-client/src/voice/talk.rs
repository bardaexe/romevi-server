// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The talk key and the game's focus, from each input poll.

use romevi_voice::state::Talk;

use super::speech::still_with_page;

/// What one poll says about talking, with what the poll before said about pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Talking {
    /// The talk key went down while a page had the keyboard and has not been let go since.
    with_page: bool,
}

impl Talking {
    pub(super) const fn new() -> Self {
        Self { with_page: false }
    }

    /// One poll: `held` are its virtual keys, `blocked` says the game is not in front or its
    /// own menu is open. The key talks only while it is down, the game is in front, no page has
    /// the keyboard, and it was not already down while a page had it.
    pub(super) fn poll(
        &mut self,
        held: &[u32],
        blocked: bool,
        page_has_keyboard: bool,
        talk_key: u32,
    ) -> Talk {
        let key = held.contains(&talk_key);
        self.with_page = still_with_page(key, page_has_keyboard, self.with_page);
        Talk {
            key_held: key && !blocked && !self.with_page,
            in_front: !blocked,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N, the default talk key.
    const KEY: u32 = 0x4E;

    #[test]
    fn the_key_talks_only_for_the_game_and_after_a_page_only_when_pressed_again() {
        let mut talking = Talking::new();
        let talks = |talking: &mut Talking, held: &[u32], blocked, page| {
            talking.poll(held, blocked, page, KEY).key_held
        };
        assert!(talks(&mut talking, &[KEY], false, false));
        assert!(!talks(&mut talking, &[], false, false));
        assert!(!talks(&mut talking, &[0x41], false, false));
        // Not in front, or the game's own menu: no talking, and not in front.
        assert!(!talks(&mut talking, &[KEY], true, false));
        assert!(!talking.poll(&[KEY], true, false, KEY).in_front);
        // Pressed while a page has the keyboard: still not talking after the page let go...
        assert!(!talks(&mut talking, &[KEY], false, true));
        assert!(!talks(&mut talking, &[KEY], false, false));
        // ...until let go and pressed again.
        assert!(!talks(&mut talking, &[], false, false));
        assert!(talks(&mut talking, &[KEY], false, false));
        // A mouse button can be the key.
        assert!(talking.poll(&[2], false, false, 2).key_held);
    }
}
