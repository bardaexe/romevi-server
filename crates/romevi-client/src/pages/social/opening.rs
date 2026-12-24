// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay's place while its page is not there yet, as the frame draws it
//! (`crate::pages::compose`): what is waited for, or why it did not open, and the player's keys on the
//! two buttons of a failure.

use std::time::Instant;

use crate::pages::notice::Panel;

/// Virtual keys: Tab, Enter, Escape, left and right.
const TAB: u32 = 0x09;
const ENTER: u32 = 0x0d;
const ESCAPE: u32 = 0x1b;
const LEFT: u32 = 0x25;
const RIGHT: u32 = 0x27;

/// The buttons of a failure, in their order.
const TRY_AGAIN: usize = 0;
const CLOSE: usize = 1;

/// What the overlay waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// The launcher: it starts, or has not given this game a link.
    Launcher,
    /// The overlay's host, which the launcher starts.
    Host,
    /// The host's first picture.
    Page,
    Failed(Why),
}

/// Why it did not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// The launcher's own words.
    Said(String),
    /// Nothing came for longer than anything takes.
    Late,
    /// Its host ended before it drew.
    Ended,
}

/// The overlay's place in a frame, until its page covers it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Opening {
    /// How far down it has slid, from 0 to 1.
    pub(crate) share: f32,
    /// When the player asked for it.
    pub(crate) since: Instant,
    pub(crate) state: State,
    /// How much of the page is over it, from 0 to 1.
    pub(crate) page: f32,
    /// It is the compact one (`romevi_nui::social::frame::place`).
    pub(crate) compact: bool,
    /// The player wants no motion.
    pub(crate) still: bool,
    /// The button of a failure that Enter presses ([`buttons`]).
    pub(crate) chosen: usize,
    /// The name of the overlay's key.
    pub(crate) key_name: String,
}

/// What the player did with a failure's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Done {
    Nothing,
    Again,
    Close,
}

/// What one poll brought to the overlay's place.
pub(super) struct Hand<'a> {
    /// The keys pressed with this poll.
    pub(super) pressed: &'a [u32],
    /// The mouse's left button was pressed with this poll.
    pub(super) clicked: bool,
    /// The button of a failure the pointer is on.
    pub(super) over: Option<usize>,
    /// The pointer moved.
    pub(super) moved: bool,
}

/// What `hand` does while the page is not there: Escape closes. After a failure (`failed`) the two
/// buttons are chosen among and pressed.
pub(super) fn handle(hand: &Hand, failed: bool, chosen: &mut usize) -> Done {
    if hand.pressed.contains(&ESCAPE) {
        return Done::Close;
    }
    if !failed {
        return Done::Nothing;
    }
    if let Some(over) = hand.over.filter(|_| hand.moved || hand.clicked) {
        *chosen = over;
    }
    for key in hand.pressed {
        match *key {
            LEFT => *chosen = TRY_AGAIN,
            RIGHT => *chosen = CLOSE,
            TAB => {
                *chosen = if *chosen == TRY_AGAIN {
                    CLOSE
                } else {
                    TRY_AGAIN
                }
            }
            _ => {}
        }
    }
    let pressed = hand.pressed.contains(&ENTER) || (hand.clicked && hand.over.is_some());
    match (pressed, *chosen) {
        (false, _) => Done::Nothing,
        (true, CLOSE) => Done::Close,
        (true, _) => Done::Again,
    }
}

/// Which of `buttons` the place `x`, `y` of the frame is on.
pub(super) fn over(buttons: Option<[Panel; 2]>, (x, y): (i32, i32)) -> Option<usize> {
    let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
    buttons?.iter().position(|button| {
        (button.x..button.x + button.width).contains(&x)
            && (button.y..button.y + button.height).contains(&y)
    })
}

/// Where the two buttons of a failure are on a frame of size `frame`, in its pixels: try again, and
/// close. None while there is no failure.
pub(crate) fn buttons(_opening: &Opening, _frame: (u32, u32)) -> Option<[Panel; 2]> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(pressed: &[u32]) -> Hand<'_> {
        Hand {
            pressed,
            clicked: false,
            over: None,
            moved: false,
        }
    }

    #[test]
    fn escape_closes_it_always_and_enter_tries_again_only_after_a_failure() {
        let mut chosen = TRY_AGAIN;
        assert_eq!(handle(&keys(&[ESCAPE]), false, &mut chosen), Done::Close);
        assert_eq!(handle(&keys(&[ENTER]), false, &mut chosen), Done::Nothing);
        assert_eq!(handle(&keys(&[ENTER]), true, &mut chosen), Done::Again);
        assert_eq!(handle(&keys(&[ESCAPE]), true, &mut chosen), Done::Close);
    }

    #[test]
    fn the_other_button_is_chosen_by_key_or_pointer() {
        let mut chosen = TRY_AGAIN;
        handle(&keys(&[TAB]), true, &mut chosen);
        assert_eq!(chosen, CLOSE);
        assert_eq!(handle(&keys(&[ENTER]), true, &mut chosen), Done::Close);
        handle(&keys(&[LEFT]), true, &mut chosen);
        assert_eq!(chosen, TRY_AGAIN);
        let pointer = |over, moved, clicked| Hand {
            pressed: &[],
            clicked,
            over,
            moved,
        };
        handle(&pointer(Some(CLOSE), false, false), true, &mut chosen);
        assert_eq!(chosen, TRY_AGAIN, "a pointer that rests there says nothing");
        handle(&pointer(Some(CLOSE), true, false), true, &mut chosen);
        assert_eq!(chosen, CLOSE);
        let click = handle(&pointer(None, false, true), true, &mut chosen);
        assert_eq!(click, Done::Nothing, "beside the buttons");
        let click = handle(&pointer(Some(TRY_AGAIN), false, true), true, &mut chosen);
        assert_eq!(click, Done::Again);
    }

    #[test]
    fn the_pointer_is_on_the_button_it_lies_on() {
        let button = |x| Panel {
            x,
            y: 100,
            width: 50,
            height: 20,
        };
        let both = Some([button(10), button(80)]);
        assert_eq!(over(both, (10, 100)), Some(TRY_AGAIN));
        assert_eq!(over(both, (129, 119)), Some(CLOSE));
        for beside in [(60, 100), (130, 100), (80, 120), (-1, 100)] {
            assert_eq!(over(both, beside), None, "{beside:?}");
        }
        assert_eq!(over(None, (10, 100)), None);
    }
}
