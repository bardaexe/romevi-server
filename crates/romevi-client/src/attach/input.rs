// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The input poll handed round: to the player's own overlay first, then to the framework's card, then to
//! the servers' pages, the in-game functions and voice. What the first two have, none of the others hears
//! of: to them the player
//! is in another window.

use crate::pages::capture::sight;
use crate::pages::card;
use crate::pages::host::{self, Input, KEYBOARD, POINTER};
use crate::pages::social::{self, Share};
use romevi_nui::social::ipc::Cursor;

/// [`Input::flags`]: the game's window is not in front.
const NOT_IN_FRONT: u32 = 2;
/// Where the cursor's shape is in the answer: the runtime shows it while the framework has the
/// mouse. An older runtime leaves these bits and shows the arrow.
const CURSOR_SHIFT: u32 = 8;

/// One poll: who has the input ([`KEYBOARD`], [`POINTER`]), and the overlay's cursor.
///
/// # Safety
/// As [`social::poll`].
pub(super) unsafe fn poll(input: *const Input) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        if let Some(flags) = host::flags(input) {
            let at_the_game = flags & NOT_IN_FRONT == 0 && !crate::platform::join::hides_ui();
            sight::polled(at_the_game, std::time::Instant::now());
        }
        let share = social::poll(input);
        let mine = matches!(share, Share::Rest { .. });
        let answering = card::poll(input, mine).map(Share::Overlay);
        let share = answering.unwrap_or(share);
        shared(
            input,
            behind(crate::platform::join::hides_the_game(), share),
        )
    }
}

/// What is left of `share` while the join's cover hides the whole picture: nobody plays blind.
fn behind(hidden: bool, share: Share) -> Share {
    match share {
        Share::Rest { .. } if hidden => Share::Overlay(Cursor::Arrow),
        share => share,
    }
}

/// The poll as `share` leaves it to everything else, and the answer for the runtime.
///
/// # Safety
/// As [`host::input`].
unsafe fn shared(input: *const Input, share: Share) -> u32 {
    match share {
        Share::Rest { keys: None, .. } => {
            // SAFETY: the caller's contract.
            unsafe { rest(input) }
        }
        Share::Rest {
            keys: Some(keys),
            withheld,
        } => {
            // SAFETY: the caller's contract; the keys live through the call.
            let taken = unsafe { rest(&with(&*input, &keys, 0)) };
            taken | if withheld { KEYBOARD } else { 0 }
        }
        Share::Overlay(cursor) => {
            // SAFETY: as above, with no keys.
            unsafe { rest(&with(&*input, &[], NOT_IN_FRONT)) };
            KEYBOARD | POINTER | (cursor as u32) << CURSOR_SHIFT
        }
    }
}

/// `input` with these keys and more flags. With the window's flag it says nothing of the mouse
/// either.
fn with(input: &Input, keys: &[u32], flags: u32) -> Input {
    let mut other = Input {
        size: std::mem::size_of::<Input>() as u32,
        keys: keys.as_ptr(),
        count: keys.len(),
        flags: input.flags | flags,
        ..*input
    };
    if flags & NOT_IN_FRONT != 0 {
        (other.x, other.y, other.wheel) = (-1, -1, 0);
    }
    other
}

/// The poll for the servers' pages, the in-game functions and voice, as it is without the overlay.
///
/// # Safety
/// As [`host::input`].
unsafe fn rest(input: *const Input) -> u32 {
    // Under the join's loading screen the pages take no keys or mouse, and voice reads none.
    if crate::platform::join::hides_ui() {
        return 0;
    }
    // SAFETY: the caller's contract, passed on.
    let taken = unsafe { host::input(input) };
    // SAFETY: as above.
    let held = unsafe { host::keys_for_functions(input, taken) };
    if let Some(held) = held {
        let page_has_keyboard = taken & KEYBOARD != 0;
        crate::voice::keys(&held.codes, held.blocked, page_has_keyboard);
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Home, and W.
    const HOME: u32 = 0x24;
    const FORWARD: u32 = 0x57;

    fn polled(keys: &[u32]) -> Input {
        Input {
            size: std::mem::size_of::<Input>() as u32,
            version: 1,
            keys: keys.as_ptr(),
            count: keys.len(),
            flags: 0,
            x: 10,
            y: 20,
            width: 1280,
            height: 720,
            wheel: 120,
            dpi: 96,
        }
    }

    /// The keys in-game functions hear of in the frame after `share`, held and pressed.
    fn functions_hear(keys: &[u32], share: Share) -> (u32, Vec<u32>, Vec<u32>) {
        // SAFETY: valid for the call.
        let answer = unsafe { shared(&polled(keys), share) };
        let heard = crate::ingame::mailbox::keys_for_tests();
        (answer, heard.held, heard.pressed)
    }

    #[test]
    fn in_game_functions_and_the_game_get_nothing_while_the_overlay_is_open() {
        let _one = crate::ingame::mailbox::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let none = || Share::Rest {
            keys: None,
            withheld: false,
        };
        // Walking, before it opens.
        let (answer, held, pressed) = functions_hear(&[FORWARD], none());
        assert_eq!((answer, held, pressed), (0, vec![FORWARD], vec![FORWARD]));
        // Open: the runtime gives the title nothing, and a script hears of no key, not even of
        // the one that opened it, whatever is held.
        let open = || Share::Overlay(Cursor::Hand);
        let (answer, held, pressed) = functions_hear(&[FORWARD, HOME, 1], open());
        assert_eq!(answer & (KEYBOARD | POINTER), KEYBOARD | POINTER);
        assert_eq!(answer >> CURSOR_SHIFT, Cursor::Hand as u32);
        assert!(held.is_empty() && pressed.is_empty());
        // Closing with Home still down: the title waits for it to be let go, scripts hear of
        // the rest alone.
        let closing = Share::Rest {
            keys: Some(vec![FORWARD]),
            withheld: true,
        };
        let (answer, held, _) = functions_hear(&[FORWARD, HOME], closing);
        assert_eq!((answer, held), (KEYBOARD, vec![FORWARD]));
        let (answer, held, _) = functions_hear(&[], none());
        assert_eq!((answer, held), (0, Vec::new()));
    }

    #[test]
    fn behind_the_whole_cover_the_game_hears_nothing() {
        let walking = || Share::Rest {
            keys: Some(vec![FORWARD]),
            withheld: false,
        };
        assert_eq!(behind(false, walking()), walking());
        assert_eq!(behind(true, walking()), Share::Overlay(Cursor::Arrow));
        // The overlay and a card keep what is theirs.
        let hand = || Share::Overlay(Cursor::Hand);
        assert_eq!(behind(true, hand()), hand());
    }

    #[test]
    fn what_the_others_get_while_it_is_open_is_a_window_that_is_not_in_front() {
        let keys = [FORWARD];
        let input = polled(&keys);
        let other = with(&input, &[], NOT_IN_FRONT);
        assert_eq!((other.count, other.flags), (0, NOT_IN_FRONT));
        assert_eq!((other.x, other.y, other.wheel), (-1, -1, 0));
        // The size stays, so that no page is laid out anew and learns of it that way.
        assert_eq!((other.width, other.height), (1280, 720));
    }
}
