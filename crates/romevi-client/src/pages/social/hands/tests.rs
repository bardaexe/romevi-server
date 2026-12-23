// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// Virtual keys: Home (the overlay's), W, A, Escape, the left Control and Alt.
const HOME: u32 = 0x24;
const FORWARD: u32 = 0x57;
const LETTER_A: u32 = 0x41;
const ESCAPE: u32 = 0x1b;
const LEFT_CONTROL: u32 = 0xa2;
const RIGHT_ALT: u32 = 0xa5;
/// A held, typing "a".
const TYPED_A: u32 = LETTER_A | ('a' as u32) << 8;

fn poll(keys: &[u32]) -> Poll<'_> {
    Poll {
        keys,
        front: true,
        pointer: (5, 6),
        size: (1280, 720),
        ..Poll::default()
    }
}

fn no_clipboard() -> Option<String> {
    panic!("the clipboard is read only when the player pastes")
}

fn key(key: u32, down: bool, text: Option<&str>) -> Input {
    Input::Key {
        key,
        down,
        text: text.map(str::to_owned),
        paste: None,
    }
}

/// Hands of an overlay opened with nothing held, the pointer already told.
fn open() -> Hands {
    let mut hands = Hands::new();
    hands.opened(&poll(&[]));
    hands.changes(&poll(&[]), HOME, no_clipboard);
    hands
}

#[test]
fn the_overlay_gets_the_mouse_and_what_is_typed_but_not_its_own_key() {
    let mut hands = Hands::new();
    assert_eq!(
        hands.resized(&poll(&[])),
        Some(Input::Resize {
            width: 1280,
            height: 720
        })
    );
    assert_eq!(hands.resized(&poll(&[])), None);
    hands.opened(&poll(&[HOME]));
    assert_eq!(
        hands.changes(&poll(&[HOME, TYPED_A, LEFT_BUTTON]), HOME, no_clipboard),
        [
            Input::MouseMove { x: 5.0, y: 6.0 },
            Input::MouseButton {
                button: 0,
                down: true
            },
            key(LETTER_A, true, Some("a")),
        ]
    );
    let scrolled = Poll {
        wheel: -120,
        ..poll(&[HOME])
    };
    assert_eq!(
        hands.changes(&scrolled, HOME, no_clipboard),
        [
            Input::Wheel { delta: -100.0 },
            Input::MouseButton {
                button: 0,
                down: false
            },
            key(LETTER_A, false, Some("a")),
        ]
    );
}

#[test]
fn a_key_held_since_before_it_opened_types_nothing_in_it() {
    let mut hands = Hands::new();
    // Walking, and shooting, as Home goes down.
    let held = [HOME, FORWARD, LEFT_BUTTON];
    hands.opened(&poll(&held));
    hands.changes(&poll(&held), HOME, no_clipboard);
    assert!(hands.changes(&poll(&held), HOME, no_clipboard).is_empty());
    // Let go, and pressed again: the overlay's.
    assert!(hands.changes(&poll(&[]), HOME, no_clipboard).is_empty());
    assert_eq!(
        hands.changes(&poll(&[FORWARD]), HOME, no_clipboard),
        [key(FORWARD, true, None)]
    );
}

#[test]
fn closing_lets_go_of_every_key_in_it_and_keeps_them_from_the_game_until_they_are_up() {
    let mut hands = open();
    hands.changes(&poll(&[TYPED_A, LEFT_BUTTON]), HOME, no_clipboard);
    let held = [HOME, TYPED_A, LEFT_BUTTON];
    assert_eq!(
        hands.closed(&poll(&held)),
        [
            Input::MouseButton {
                button: 0,
                down: false
            },
            key(LETTER_A, false, Some("a")),
        ]
    );
    // The game waits for all of them, and hears meanwhile only of what is new.
    assert!(hands.keeps(&poll(&held), HOME));
    assert_eq!(
        hands.rest(&poll(&[TYPED_A, FORWARD]), HOME),
        [FORWARD],
        "a script hears of W, not of what was typed"
    );
    assert!(hands.keeps(&poll(&[TYPED_A, FORWARD]), HOME));
    assert!(!hands.keeps(&poll(&[FORWARD]), HOME));
    // Pressed again after that: the game's as ever.
    assert!(!hands.keeps(&poll(&[TYPED_A]), HOME));
    assert!(hands.closed(&poll(&[])).is_empty(), "nothing is left down");
}

#[test]
fn escape_that_closed_it_does_not_open_the_game_s_menu() {
    let mut hands = open();
    hands.changes(&poll(&[ESCAPE]), HOME, no_clipboard);
    hands.closed(&poll(&[ESCAPE]));
    assert!(hands.keeps(&poll(&[ESCAPE]), HOME));
    assert!(hands.rest(&poll(&[ESCAPE]), HOME).is_empty());
    assert!(!hands.keeps(&poll(&[]), HOME));
    // The pad's B, which did the same, and a stick still pushed.
    let pad = Poll {
        pad: Pad {
            buttons: 0x8,
            ..Pad::default()
        },
        ..poll(&[])
    };
    hands.opened(&poll(&[]));
    hands.closed(&pad);
    assert!(hands.keeps(&pad, HOME));
    assert!(!hands.keeps(&poll(&[]), HOME));
}

#[test]
fn its_own_key_is_nobody_else_s_even_while_it_is_closed() {
    let mut hands = Hands::new();
    let held = [HOME, FORWARD];
    assert!(hands.keeps(&poll(&held), HOME));
    assert_eq!(hands.rest(&poll(&held), HOME), [FORWARD]);
    // Another key bound: Home is any key again.
    assert!(!hands.keeps(&poll(&held), 0x23));
}

#[test]
fn the_clipboard_goes_along_with_control_and_v_alone() {
    let mut hands = open();
    let paste = |hands: &mut Hands, keys: &[u32]| {
        hands
            .changes(&poll(keys), HOME, || Some("pasted".to_owned()))
            .into_iter()
            .find_map(|word| match word {
                Input::Key {
                    key: V,
                    down: true,
                    paste,
                    ..
                } => Some(paste),
                _ => None,
            })
    };
    assert_eq!(paste(&mut hands, &[V]), Some(None));
    paste(&mut hands, &[]);
    assert_eq!(
        paste(&mut hands, &[V, LEFT_CONTROL]),
        Some(Some("pasted".to_owned()))
    );
    // Held: once.
    assert_eq!(paste(&mut hands, &[V, LEFT_CONTROL]), None);
    paste(&mut hands, &[]);
    // AltGr is Control and Alt: a character, no paste.
    assert_eq!(paste(&mut hands, &[V, LEFT_CONTROL, RIGHT_ALT]), Some(None));
    paste(&mut hands, &[]);
    // Every other key, with Control too: never read.
    hands.changes(&poll(&[LETTER_A, LEFT_CONTROL]), HOME, no_clipboard);
}

#[test]
fn alt_and_f4_are_the_window_s() {
    let mut hands = open();
    let words = hands.changes(&poll(&[RIGHT_ALT, F4]), HOME, no_clipboard);
    assert_eq!(words, [key(RIGHT_ALT, true, None)]);
}

#[test]
fn a_window_that_is_not_in_front_gives_nothing_and_lets_go() {
    let mut hands = open();
    hands.changes(&poll(&[TYPED_A]), HOME, no_clipboard);
    let away = Poll {
        front: false,
        pointer: (90, 90),
        wheel: 120,
        ..poll(&[TYPED_A])
    };
    assert_eq!(
        hands.changes(&away, HOME, no_clipboard),
        [key(LETTER_A, false, Some("a"))]
    );
}
