// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the player's keys and pointer do with a card's buttons, as a rule alone.

/// Virtual keys: Tab, Enter, left and right. The controller's A is Enter, its cross left and right
/// (`crate::pages::social`).
const TAB: u32 = 0x09;
const ENTER: u32 = 0x0d;
const LEFT: u32 = 0x25;
const RIGHT: u32 = 0x27;

/// What one poll brought.
pub(super) struct Hand<'a> {
    /// The keys pressed with this poll.
    pub(super) pressed: &'a [u32],
    /// The mouse's left button was pressed with it.
    pub(super) clicked: bool,
    /// The button the pointer is on.
    pub(super) over: Option<usize>,
    /// The pointer moved.
    pub(super) moved: bool,
}

/// The button `hand` presses among `count`; `chosen` is the one Enter presses, if any. Escape is
/// nothing: the player leaves by saying so.
pub(super) fn pressed(hand: &Hand, count: usize, chosen: &mut Option<usize>) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let over = hand.over.filter(|over| *over < count);
    if hand.moved || hand.clicked {
        *chosen = over.or(*chosen);
    }
    let last = count - 1;
    for key in hand.pressed {
        let next = match (*key, *chosen) {
            (LEFT | RIGHT | TAB, None) => 0,
            (LEFT, Some(at)) => at.saturating_sub(1),
            (RIGHT, Some(at)) => (at + 1).min(last),
            (TAB, Some(at)) => (at + 1) % count,
            _ => continue,
        };
        *chosen = Some(next);
    }
    if hand.clicked && over.is_some() {
        return over;
    }
    chosen.filter(|_| hand.pressed.contains(&ENTER))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ESCAPE: u32 = 0x1b;

    fn keys(pressed: &[u32]) -> Hand<'_> {
        Hand {
            pressed,
            clicked: false,
            over: None,
            moved: false,
        }
    }

    #[test]
    fn a_button_that_is_not_chosen_yet_is_not_pressed_by_accident() {
        let mut chosen = None;
        assert_eq!(pressed(&keys(&[ENTER]), 1, &mut chosen), None);
        assert_eq!(pressed(&keys(&[ESCAPE]), 1, &mut chosen), None);
        assert_eq!(pressed(&keys(&[TAB]), 1, &mut chosen), None);
        assert_eq!(chosen, Some(0));
        assert_eq!(pressed(&keys(&[ENTER]), 1, &mut chosen), Some(0));
    }

    #[test]
    fn the_arrows_stop_at_the_ends_and_tab_goes_round() {
        let mut chosen = Some(0);
        for (key, at) in [(LEFT, 0), (RIGHT, 1), (RIGHT, 1), (TAB, 0), (TAB, 1)] {
            assert_eq!(pressed(&keys(&[key]), 2, &mut chosen), None);
            assert_eq!(chosen, Some(at));
        }
        assert_eq!(pressed(&keys(&[ENTER]), 2, &mut chosen), Some(1));
        assert_eq!(pressed(&keys(&[ENTER]), 0, &mut chosen), None);
    }

    #[test]
    fn the_pointer_chooses_as_it_moves_and_presses_only_what_it_is_on() {
        let pointer = |over, moved, clicked| Hand {
            pressed: &[],
            clicked,
            over,
            moved,
        };
        let mut chosen = Some(0);
        assert_eq!(
            pressed(&pointer(Some(1), false, false), 2, &mut chosen),
            None
        );
        assert_eq!(chosen, Some(0), "a pointer that rests there says nothing");
        assert_eq!(
            pressed(&pointer(Some(1), true, false), 2, &mut chosen),
            None
        );
        assert_eq!(chosen, Some(1));
        assert_eq!(pressed(&pointer(None, false, true), 2, &mut chosen), None);
        assert_eq!(
            pressed(&pointer(Some(0), false, true), 2, &mut chosen),
            Some(0)
        );
    }
}
