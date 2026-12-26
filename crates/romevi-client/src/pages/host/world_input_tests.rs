// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's hands on a page in the world: a stand-in for the host hears the words.

use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use romevi_session::nui::dui::{Picture, Quad};

use super::super::focus::DEAF;
use super::super::holders::Holder;
use super::super::input::{Drawn, ESCAPE, ESCAPE_HOLD};
use super::super::process::{Nui, Out};
use super::super::tests::{arrived, given, input, stand_in};
use super::super::{KEYBOARD, POINTER};
use super::*;
use crate::pages::dui;

const BOTH: u32 = KEYBOARD | POINTER;
const LEFT: u32 = 1;
/// The window of the tests' polls is 1280 by 720: its middle, and the sky beside the page.
const MIDDLE: (i32, i32) = (640, 360);
const BESIDE: (i32, i32) = (1200, 360);

/// Looks north; a metre ahead the picture's edges are a metre aside.
const VIEW: View = View {
    position: [0.0; 3],
    right: [1.0, 0.0, 0.0],
    forward: [0.0, 1.0, 0.0],
    up: [0.0, 0.0, 1.0],
    half: [1.0, 1.0],
};

const IN_WORLD: Drawn = Drawn {
    screen: true,
    world: Some(Some(VIEW)),
};

/// DUI `id`, 400 by 200 pixels on four by two metres, five metres before the camera. Each test has
/// numbers of its own: a game has one list of them.
fn stands(id: u32) {
    let picture = Picture {
        width: 400,
        height: 200,
        transparent: false,
        fps: 30,
    };
    dui::create(id, "bank".into(), "a.html".into(), picture);
    let quad = Quad {
        position: [0.0, 5.0, 0.0],
        rotation: [0.0, 0.0, 180.0],
        width: 4.0,
        height: 2.0,
    };
    dui::surface(id, "front".into(), quad);
}

/// One poll with the mouse at `mouse`: the answer, and what the host was told.
fn poll(
    (nui, words): &(Nui, mpsc::Receiver<Out>),
    mouse: (i32, i32),
    keys: &[u32],
    now: Instant,
) -> (u32, Vec<ToHost>) {
    let answer = nui.poll(&input(keys, mouse.0, mouse.1, 0, 0), keys, IN_WORLD, now);
    let told = words.try_iter().filter_map(|out| match out {
        Out::Say(ToHost::Resize { .. }) => None,
        Out::Say(word) => Some(word),
        _ => None,
    });
    (answer, told.collect())
}

fn focus(view: u32, focus: bool) -> ToHost {
    ToHost::ViewFocus {
        view,
        focus,
        cursor: focus,
    }
}

fn button(down: bool) -> ToHost {
    ToHost::MouseButton { button: 0, down }
}

#[test]
fn the_mouse_moves_presses_and_drags_on_the_page_and_does_nothing_beside_it() {
    const ID: u32 = 7001;
    stands(ID);
    let host = stand_in();
    let now = Instant::now();
    // The click that opened it is still held: it is not the page's.
    host.0.view_focus(ID, true, true, now);
    let (answer, told) = poll(&host, MIDDLE, &[LEFT], now);
    assert_eq!(answer, BOTH);
    assert_eq!(told[0], focus(ID, true));
    let ToHost::MouseMove { x, y } = told[1] else {
        panic!("{told:?}");
    };
    assert!(
        (x - 200.0).abs() < 1.0 && (y - 100.0).abs() < 1.0,
        "{told:?}"
    );
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(poll(&host, MIDDLE, &[], now).1.is_empty());
    assert_eq!(poll(&host, MIDDLE, &[LEFT], now).1, [button(true)]);
    // Dragged past the edge it stays on the page, and is let go there.
    let (_, told) = poll(&host, BESIDE, &[LEFT], now);
    assert!(matches!(told[..], [ToHost::MouseMove { x, .. }] if x == 399.0));
    assert_eq!(poll(&host, BESIDE, &[], now).1, [button(false)]);
    // Beside the page: nothing is pointed at, and a press there is not the page's, not even
    // once the mouse is on it.
    assert_eq!(poll(&host, BESIDE, &[], now).1, [ToHost::MouseLeave]);
    let (answer, told) = poll(&host, BESIDE, &[LEFT], now);
    assert!(answer == BOTH && told.is_empty(), "the game hears no click");
    let (_, told) = poll(&host, MIDDLE, &[LEFT], now);
    assert!(matches!(told[..], [ToHost::MouseMove { .. }]), "{told:?}");
    assert!(poll(&host, MIDDLE, &[], now).1.is_empty());
    // The wheel turns the page only when the mouse is on it.
    let wheel = |mouse: (i32, i32)| {
        let turned = input(&[], mouse.0, mouse.1, 120, 0);
        host.0.poll(&turned, &[], IN_WORLD, now);
        let scrolled = |out| matches!(out, Out::Say(ToHost::Wheel { .. }));
        host.1.try_iter().any(scrolled)
    };
    assert!(wheel(MIDDLE) && !wheel(BESIDE));
    dui::delete(ID);
}

/// The mod reads the mouse's buttons only from the poll after a page got the mouse; and with frame
/// generation there are several polls to each frame of the game.
#[test]
fn as_a_mod_a_button_held_before_is_not_a_press_and_more_polls_are_not_more_clicks() {
    const ID: u32 = 7005;
    const POLLS_TO_A_FRAME: usize = 6;
    stands(ID);
    let host = stand_in();
    let now = Instant::now();
    host.0.view_focus(ID, true, true, now);
    // Held for the game while the page got the mouse: the first poll cannot say so.
    assert_eq!(poll(&host, MIDDLE, &[], now).0, BOTH);
    assert!(poll(&host, MIDDLE, &[LEFT], now).1.is_empty());
    assert!(poll(&host, MIDDLE, &[], now).1.is_empty());
    let frame = |keys: &[u32]| -> Vec<ToHost> {
        (0..POLLS_TO_A_FRAME)
            .flat_map(|_| poll(&host, MIDDLE, keys, now).1)
            .collect()
    };
    assert_eq!(frame(&[LEFT]), [button(true)]);
    assert_eq!(frame(&[]), [button(false)]);
    dui::delete(ID);
}

#[test]
fn a_page_over_the_screen_takes_its_turn_and_gives_it_back() {
    const ID: u32 = 7002;
    stands(ID);
    let host = stand_in();
    let now = Instant::now();
    let typed = [u32::from(b'A') | (u32::from('a') << 8)];
    host.0.view_focus(ID, true, true, now);
    poll(&host, MIDDLE, &[], now);
    assert_eq!(poll(&host, MIDDLE, &typed, now).1.len(), 1);
    // A chat opens while the key is down: it goes up on the page in the world first.
    arrived(&host.0, "chat");
    given(&host.0, "chat");
    assert_eq!(host.0.focused_view(), None);
    let (answer, told) = poll(&host, MIDDLE, &typed, now);
    assert_eq!(answer, BOTH);
    assert!(matches!(told[0], ToHost::Key { down: false, .. }));
    assert_eq!(told[1..3], [ToHost::MouseLeave, focus(ID, false)]);
    assert_eq!(told[3], ToHost::MouseMove { x: 640.0, y: 360.0 });
    assert_eq!(told.len(), 4, "the chat does not type the key: {told:?}");
    // It closes: the page in the world has the hands again.
    host.0
        .focus
        .holders
        .lock()
        .unwrap()
        .take(&Holder::Page("chat".into()));
    host.0.refocus();
    let (_, told) = poll(&host, MIDDLE, &[], now);
    assert_eq!(told[0], focus(ID, true));
    // Its script lets go: the player has the game.
    host.0.view_focus(ID, false, false, now);
    let (answer, told) = poll(&host, MIDDLE, &[], now);
    assert_eq!(answer, 0);
    assert_eq!(told, [ToHost::MouseLeave, focus(ID, false)]);
    dui::delete(ID);
}

#[test]
fn escape_held_frees_the_player_also_from_a_script_that_asks_again_every_frame() {
    const ID: u32 = 7003;
    stands(ID);
    let host = stand_in();
    let start = Instant::now();
    host.0.view_focus(ID, true, true, start);
    assert_eq!(poll(&host, MIDDLE, &[ESCAPE], start).0, BOTH);
    let over = start + ESCAPE_HOLD;
    poll(&host, MIDDLE, &[ESCAPE], over);
    assert_eq!(host.0.focused_view(), None);
    // Asked again every 16 ms for ten seconds: not heard.
    let frame = Duration::from_millis(16);
    let mut now = over;
    while now < over + Duration::from_secs(10) {
        now += frame;
        host.0.view_focus(ID, true, true, now);
        assert_eq!(host.0.focused_view(), None);
    }
    assert_eq!(poll(&host, MIDDLE, &[], now).0, 0);
    // Asked at a key press later: heard.
    host.0.view_focus(ID, true, true, now + DEAF);
    assert_eq!(host.0.focused_view(), Some(ID));
    assert!(host.0.released.lock().unwrap().is_empty());
    dui::delete(ID);
}

#[test]
fn a_page_that_is_not_drawn_or_is_gone_holds_nothing() {
    const ID: u32 = 7004;
    stands(ID);
    let host = stand_in();
    let now = Instant::now();
    host.0.view_focus(ID, true, false, now);
    // The keyboard without the mouse: the camera and the shots stay the game's.
    assert_eq!(poll(&host, MIDDLE, &[], now).0, KEYBOARD);
    let nothing_drawn = Drawn {
        screen: true,
        world: None,
    };
    let still = input(&[], 1, 1, 0, 0);
    assert_eq!(host.0.poll(&still, &[], nothing_drawn, now), 0);
    host.0.answers.store(false, Ordering::Release);
    assert_eq!(poll(&host, MIDDLE, &[], now).0, 0, "its host hangs");
    host.0.answers.store(true, Ordering::Release);
    assert_eq!(poll(&host, MIDDLE, &[], now).0, KEYBOARD);
    // The page is taken from the world, by its script or with its resource.
    dui::delete(ID);
    host.0.refocus();
    assert_eq!(poll(&host, MIDDLE, &[], now).0, 0);
    // A page that never was takes nothing.
    host.0.view_focus(ID, true, true, now);
    assert_eq!(poll(&host, MIDDLE, &[], now).0, 0);
}
