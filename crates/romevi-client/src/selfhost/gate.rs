// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who has the player's input while a page has it, in two layers (the decisions only; the OS
//! side is `window.rs`, `gameinput.rs`):
//!
//! - **The title's boundary**: the title reads its input through GameInput; while a page has the
//!   keyboard every pad (gamepads and every other kind) and every key read as idle, and while it
//!   has the mouse the mouse rests ([`MouseRest`]).
//! - **The OS boundary**: the runtime reads the keyboard and mouse itself (window messages, raw input,
//!   `GetAsyncKeyState`) to map them to the pad and for its own menu (F10). While a page has them,
//!   presses and movement are swallowed or neutralised; releases always pass, so nothing stays
//!   held when the page lets go.
//!
//! Always: closing the window and Alt+F4 pass.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::pages::host::{KEYBOARD, POINTER};

/// What the pages hold now: [`KEYBOARD`], [`POINTER`], as the last poll answered.
static HELD: AtomicU32 = AtomicU32::new(0);
/// The cursor's shape while they have the mouse, as the last poll answered.
static CURSOR: AtomicU32 = AtomicU32::new(0);
/// Where the cursor's shape is in a poll's answer, and its bits.
const CURSOR_SHIFT: u32 = 8;
const CURSOR_BITS: u32 = 0xFF;

/// After each poll, its answer: what the pages hold, and the cursor they show.
pub fn set(answer: u32) {
    HELD.store(answer & (KEYBOARD | POINTER), Ordering::Release);
    CURSOR.store(answer >> CURSOR_SHIFT & CURSOR_BITS, Ordering::Release);
}

/// The cursor's shape while the pages have the mouse: its place in `super::os::CURSORS`.
pub fn cursor() -> u32 {
    CURSOR.load(Ordering::Acquire)
}

/// What the pages hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub keyboard: bool,
    pub pointer: bool,
}

impl Held {
    pub fn now() -> Held {
        Held::from_bits(HELD.load(Ordering::Acquire))
    }

    pub fn from_bits(bits: u32) -> Held {
        Held {
            keyboard: bits & KEYBOARD != 0,
            pointer: bits & POINTER != 0,
        }
    }

    /// A page has the focus (the keyboard, the mouse or both).
    pub fn focus(self) -> bool {
        self.keyboard || self.pointer
    }
}

pub const VK_LBUTTON: u32 = 0x01;
pub const VK_RBUTTON: u32 = 0x02;
pub const VK_MBUTTON: u32 = 0x04;
pub const VK_XBUTTON1: u32 = 0x05;
pub const VK_XBUTTON2: u32 = 0x06;
pub const VK_F4: u32 = 0x73;
/// A character with no key of its own (IME, `SendInput` text).
pub const VK_PACKET: u32 = 0xE7;

pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_INPUT: u32 = 0x00FF;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_DEADCHAR: u32 = 0x0103;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_SYSCHAR: u32 = 0x0106;
pub const WM_SYSDEADCHAR: u32 = 0x0107;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_RBUTTONDBLCLK: u32 = 0x0206;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MBUTTONDBLCLK: u32 = 0x0209;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_XBUTTONDOWN: u32 = 0x020B;
pub const WM_XBUTTONUP: u32 = 0x020C;
pub const WM_XBUTTONDBLCLK: u32 = 0x020D;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;

/// What the window's own procedure does with a message, ahead of the runtime's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The runtime gets it.
    Pass,
    /// Nobody does (answered 0).
    Swallow,
    /// A key for the pages: kept for the next poll, the runtime does not get it.
    KeyDown(u32),
    /// A key let go: kept for the next poll; the runtime gets it too (it may have seen it go down).
    KeyUp(u32),
    /// A key let go that the runtime must not see (F10 while a page has the focus).
    KeyUpSwallowed(u32),
    /// Text for the pages; the runtime does not get it.
    Text(char),
    /// The wheel for the pages, in notches of 120; the runtime does not get it.
    Wheel(i32),
    /// Show the arrow: a page has the mouse.
    Cursor,
}

/// Decide a window message (`message`, `wparam`, `lparam`) given what the pages hold.
pub fn route(message: u32, wparam: usize, lparam: isize, held: Held) -> Route {
    let vk = (wparam & 0xFF) as u32;
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let alt = lparam & (1 << 29) != 0;
            if vk == VK_F4 && message == WM_SYSKEYDOWN && alt {
                // Alt+F4 closes the game whatever holds the keyboard.
                Route::Pass
            } else if held.keyboard || (held.focus() && is_menu(vk)) {
                // A page's keys; the runtime's menu key while any page holds anything.
                Route::KeyDown(vk)
            } else {
                Route::Pass
            }
        }
        WM_KEYUP | WM_SYSKEYUP => {
            if held.focus() && is_menu(vk) {
                Route::KeyUpSwallowed(vk)
            } else {
                Route::KeyUp(vk)
            }
        }
        WM_CHAR | WM_SYSCHAR if held.keyboard => {
            char::from_u32(wparam as u32).map_or(Route::Swallow, Route::Text)
        }
        WM_DEADCHAR | WM_SYSDEADCHAR if held.keyboard => Route::Swallow,
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL if held.pointer => {
            if message == WM_MOUSEWHEEL {
                Route::Wheel(i32::from((wparam >> 16) as u16 as i16))
            } else {
                Route::Swallow
            }
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK
        | WM_MBUTTONDOWN | WM_MBUTTONDBLCLK | WM_XBUTTONDOWN | WM_XBUTTONDBLCLK
            if held.pointer =>
        {
            Route::Swallow
        }
        WM_SETCURSOR if held.pointer => Route::Cursor,
        // Button releases, raw input (neutralised where the runtime reads it, `neutralise_raw`),
        // closing, activation and everything else.
        _ => Route::Pass,
    }
}

/// Whether `vk` opens the runtime's own menu.
fn is_menu(vk: u32) -> bool {
    crate::platform::host::runtime().menu_key == vk
}

/// `GetAsyncKeyState` as the runtime sees it: whether to answer "up" for `vk`.
pub fn async_key_hidden(vk: i32, held: Held) -> bool {
    let vk = (vk & 0xFF) as u32;
    match vk {
        VK_LBUTTON | VK_RBUTTON | VK_MBUTTON | VK_XBUTTON1 | VK_XBUTTON2 => held.pointer,
        _ if is_menu(vk) => held.focus(),
        _ => held.keyboard,
    }
}

/// The keys for the pages, from the window's messages, as the poll gives them: each key held,
/// with its character above bit 8 (`crate::pages::host::input`). Text comes from `WM_CHAR`: a key
/// whose character is still in the queue waits for it before the poll sees it. A key pressed
/// and let go between two polls is seen held by one of them, and one pressed again before its
/// release was seen is seen let go, then held again: two equal letters typed fast are two.
#[derive(Debug, Default)]
pub struct Typing {
    held: BTreeMap<u32, Option<char>>,
    /// Let go since the last poll, still shown once.
    released: Vec<u32>,
    /// Pressed again before that release was shown, in the order they came.
    again: Vec<Press>,
    /// The keys the last poll gave.
    shown: BTreeSet<u32>,
    /// Pressed, its character not yet arrived.
    waiting: Option<u32>,
    /// Characters with no key (`VK_PACKET`), shown for one poll each.
    loose: Vec<char>,
    /// Wheel since the last poll.
    wheel: i32,
    /// The wheel came through window messages: raw input's is then not counted again.
    legacy_wheel: bool,
}

/// A press that waits until the poll has shown the key let go.
#[derive(Debug)]
struct Press {
    vk: u32,
    text: Option<char>,
    /// Let go meanwhile.
    up: bool,
}

impl Typing {
    pub const EMPTY: Typing = Typing {
        held: BTreeMap::new(),
        released: Vec::new(),
        again: Vec::new(),
        shown: BTreeSet::new(),
        waiting: None,
        loose: Vec::new(),
        wheel: 0,
        legacy_wheel: false,
    };

    /// A key went down; `text_follows`: a `WM_CHAR` for it is already queued.
    pub fn key_down(&mut self, vk: u32, text_follows: bool) {
        if vk == 0 || vk > 0xFE {
            return;
        }
        self.waiting = text_follows.then_some(vk);
        // Let go, and no poll has shown it so: the last one still gave it held.
        let unseen = self.released.contains(&vk)
            || (self.shown.contains(&vk) && !self.held.contains_key(&vk));
        match self.last_again(vk).map(|press| press.up) {
            // Held down: the same press goes on.
            Some(false) => {}
            None if !unseen => {
                self.held.entry(vk).or_insert(None);
            }
            _ => self.again.push(Press {
                vk,
                text: None,
                up: false,
            }),
        }
    }

    /// The last press of `vk` that waits to be shown.
    fn last_again(&mut self, vk: u32) -> Option<&mut Press> {
        self.again.iter_mut().rev().find(|press| press.vk == vk)
    }

    pub fn text(&mut self, ch: char) {
        let waiting = self.waiting.take();
        if let Some(press) = waiting.and_then(|vk| self.last_again(vk)) {
            press.text = Some(ch);
            return;
        }
        match waiting {
            Some(vk) if self.held.contains_key(&vk) || self.released.contains(&vk) => {
                self.held.insert(vk, Some(ch));
            }
            _ => self.loose.push(ch),
        }
    }

    pub fn key_up(&mut self, vk: u32) {
        if let Some(press) = self.last_again(vk) {
            press.up = true;
            return;
        }
        if self.held.contains_key(&vk) && self.waiting != Some(vk) {
            self.released.push(vk);
        } else {
            self.held.remove(&vk);
        }
    }

    pub fn wheel(&mut self, delta: i32, legacy: bool) {
        if legacy {
            self.legacy_wheel = true;
        } else if self.legacy_wheel {
            return;
        }
        self.wheel = self.wheel.saturating_add(delta).clamp(-2400, 2400);
    }

    /// Forget everything (the pages let go, or the window lost the focus).
    pub fn clear(&mut self) {
        let legacy = self.legacy_wheel;
        *self = Typing::default();
        self.legacy_wheel = legacy;
    }

    /// The presses whose key the last poll showed let go are held now, one of each key.
    fn press_again(&mut self) {
        let mut at = 0;
        while let Some(press) = self.again.get(at) {
            let vk = press.vk;
            let last = self.again.iter().rposition(|press| press.vk == vk) == Some(at);
            if self.shown.contains(&vk)
                || self.held.contains_key(&vk)
                || (last && self.waiting == Some(vk))
            {
                at += 1;
                continue;
            }
            let press = self.again.remove(at);
            self.held.insert(vk, press.text);
            if press.up {
                self.released.push(vk);
            }
        }
    }

    /// One poll: the keys to show, and the wheel since the last one.
    pub fn poll(&mut self) -> (Vec<u32>, i32) {
        self.press_again();
        let mut keys: Vec<u32> = self
            .held
            .iter()
            .filter(|(vk, _)| self.waiting != Some(**vk))
            .map(|(vk, ch)| vk | ch.map_or(0, |c| u32::from(c) << 8))
            .collect();
        for vk in self.released.drain(..) {
            self.held.remove(&vk);
        }
        // Loose text, one character every other poll: a key that is down, then up again.
        if !self.loose.is_empty() && !self.shown.contains(&VK_PACKET) {
            let ch = self.loose.remove(0);
            keys.push(VK_PACKET | (u32::from(ch) << 8));
        }
        self.shown = keys.iter().map(|key| key & 0xFF).collect();
        (keys, std::mem::take(&mut self.wheel))
    }
}

/// The mouse as the title reads it while a page has it: still. GameInput's mouse positions and
/// wheels add up; while a page has the mouse the title keeps seeing where it was, and once the
/// page lets go it sees it from there on, without the jump of everything that moved meanwhile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseRest {
    /// What has been hidden, taken off every reading: x, y, wheel x, wheel y.
    offset: [i64; 4],
    /// The last reading shown while the page had the mouse.
    shown: Option<[i64; 4]>,
    /// The real reading when the page took it.
    taken: Option<[i64; 4]>,
}

impl MouseRest {
    pub const fn new() -> MouseRest {
        MouseRest {
            offset: [0; 4],
            shown: None,
            taken: None,
        }
    }

    /// What the title sees for `real` (x, y, wheel x, wheel y).
    pub fn apply(&mut self, real: [i64; 4], held: bool) -> [i64; 4] {
        if held {
            let taken = *self.taken.get_or_insert(real);
            let shown = *self.shown.get_or_insert(std::array::from_fn(|i| {
                taken[i].wrapping_sub(self.offset[i])
            }));
            return shown;
        }
        if let Some(taken) = self.taken.take() {
            // Everything that moved while it was held: [taken, real).
            for (i, offset) in self.offset.iter_mut().enumerate() {
                *offset = offset.wrapping_add(real[i].wrapping_sub(taken[i]));
            }
            self.shown = None;
        }
        std::array::from_fn(|i| real[i].wrapping_sub(self.offset[i]))
    }
}

/// Raw input as the runtime reads it (`GetRawInputData`), made harmless while a page has it: a key
/// press becomes no key, mouse movement and presses go, releases stay. `data` is one `RAWINPUT`
/// (x64 layout). Returns the wheel it held, for the pages, when the pointer is held.
pub fn neutralise_raw(data: &mut [u8], held: Held) -> Option<i32> {
    const HEADER: usize = 24;
    const MOUSE: u32 = 0;
    const KEYBOARD_TYPE: u32 = 1;
    let kind = u32::from_le_bytes(data.get(0..4)?.try_into().ok()?);
    let body = data.get_mut(HEADER..)?;
    match kind {
        MOUSE if held.pointer && body.len() >= 24 => {
            let flags = u16::from_le_bytes([body[0], body[1]]);
            let buttons = u16::from_le_bytes([body[4], body[5]]);
            let data_word = u16::from_le_bytes([body[6], body[7]]) as i16;
            const WHEEL: u16 = 0x0400;
            // Releases of left, right, middle, 4 and 5.
            const UPS: u16 = 0x0002 | 0x0008 | 0x0020 | 0x0080 | 0x0200;
            let wheel = (buttons & WHEEL != 0).then_some(i32::from(data_word));
            let kept = buttons & UPS;
            body[4..6].copy_from_slice(&kept.to_le_bytes());
            // The button data only ever carries the wheels, which went.
            body[6..8].copy_from_slice(&0u16.to_le_bytes());
            // Relative movement goes; an absolute position (a tablet, a remote desktop) stays.
            if flags & 0x0001 == 0 {
                body[12..20].fill(0);
            }
            wheel
        }
        KEYBOARD_TYPE if body.len() >= 16 => {
            let flags = u16::from_le_bytes([body[2], body[3]]);
            let vk = u32::from(u16::from_le_bytes([body[6], body[7]]));
            let press = flags & 0x0001 == 0;
            let hidden = if is_menu(vk) {
                held.focus()
            } else {
                held.keyboard
            };
            if press && hidden {
                // No key: 0xFF is no virtual key, scan code 0.
                body[0..2].copy_from_slice(&0u16.to_le_bytes());
                body[6..8].copy_from_slice(&0xFFu16.to_le_bytes());
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The menu key of the runtime the tests take.
    const VK_F10: u32 = 0x79;

    const NONE: Held = Held {
        keyboard: false,
        pointer: false,
    };
    const KEYS: Held = Held {
        keyboard: true,
        pointer: false,
    };
    const BOTH: Held = Held {
        keyboard: true,
        pointer: true,
    };
    const MOUSE_ONLY: Held = Held {
        keyboard: false,
        pointer: true,
    };

    #[test]
    fn without_a_page_the_runtime_gets_everything() {
        for message in [
            WM_KEYDOWN,
            WM_SYSKEYDOWN,
            WM_CHAR,
            WM_MOUSEMOVE,
            WM_LBUTTONDOWN,
            WM_MOUSEWHEEL,
            WM_INPUT,
            WM_SETCURSOR,
        ] {
            assert_eq!(route(message, 0x41, 0, NONE), Route::Pass, "{message:#x}");
        }
        assert_eq!(route(WM_KEYUP, 0x41, 0, NONE), Route::KeyUp(0x41));
        assert!(!async_key_hidden(0x41, NONE));
        assert!(!async_key_hidden(VK_F10 as i32, NONE));
    }

    #[test]
    fn a_page_with_the_keyboard_takes_keys_and_text_but_not_releases() {
        assert_eq!(route(WM_KEYDOWN, 0x41, 0, KEYS), Route::KeyDown(0x41));
        assert_eq!(route(WM_CHAR, 'a' as usize, 0, KEYS), Route::Text('a'));
        assert_eq!(route(WM_DEADCHAR, '^' as usize, 0, KEYS), Route::Swallow);
        assert_eq!(route(WM_KEYUP, 0x41, 0, KEYS), Route::KeyUp(0x41));
        // The mouse stays the runtime's.
        assert_eq!(route(WM_LBUTTONDOWN, 1, 0, KEYS), Route::Pass);
        assert!(async_key_hidden(0x57, KEYS));
        assert!(!async_key_hidden(VK_LBUTTON as i32, KEYS));
    }

    #[test]
    fn the_runtimes_menu_key_is_taken_with_any_focus() {
        for held in [KEYS, MOUSE_ONLY, BOTH] {
            assert_eq!(
                route(WM_SYSKEYDOWN, VK_F10 as usize, 0, held),
                Route::KeyDown(VK_F10)
            );
            assert_eq!(
                route(WM_SYSKEYUP, VK_F10 as usize, 0, held),
                Route::KeyUpSwallowed(VK_F10)
            );
            assert!(async_key_hidden(VK_F10 as i32, held));
        }
        assert_eq!(route(WM_SYSKEYDOWN, VK_F10 as usize, 0, NONE), Route::Pass);
    }

    #[test]
    fn alt_f4_always_passes() {
        assert_eq!(
            route(WM_SYSKEYDOWN, VK_F4 as usize, 1 << 29, BOTH),
            Route::Pass
        );
        // F4 alone is a key like any other.
        assert_eq!(
            route(WM_KEYDOWN, VK_F4 as usize, 0, BOTH),
            Route::KeyDown(VK_F4)
        );
    }

    #[test]
    fn a_page_with_the_mouse_takes_moves_presses_and_the_wheel() {
        assert_eq!(route(WM_MOUSEMOVE, 0, 0, MOUSE_ONLY), Route::Swallow);
        assert_eq!(route(WM_RBUTTONDOWN, 2, 0, MOUSE_ONLY), Route::Swallow);
        assert_eq!(route(WM_RBUTTONUP, 2, 0, MOUSE_ONLY), Route::Pass);
        assert_eq!(
            route(
                WM_MOUSEWHEEL,
                (-120i16 as u16 as usize) << 16,
                0,
                MOUSE_ONLY
            ),
            Route::Wheel(-120)
        );
        assert_eq!(route(WM_SETCURSOR, 0, 0, MOUSE_ONLY), Route::Cursor);
        // The keyboard stays the runtime's.
        assert_eq!(route(WM_KEYDOWN, 0x57, 0, MOUSE_ONLY), Route::Pass);
        assert!(async_key_hidden(VK_RBUTTON as i32, MOUSE_ONLY));
        assert!(!async_key_hidden(0x57, MOUSE_ONLY));
    }

    #[test]
    fn two_equal_letters_typed_between_two_polls_are_two() {
        let l = 0x4C | ('l' as u32) << 8;
        let mut typing = Typing::default();
        let press = |typing: &mut Typing| {
            typing.key_down(0x4C, true);
            typing.text('l');
            typing.key_up(0x4C);
        };
        press(&mut typing);
        press(&mut typing);
        press(&mut typing);
        let polls: Vec<Vec<u32>> = (0..7).map(|_| typing.poll().0).collect();
        let none = Vec::new();
        assert_eq!(
            polls,
            [
                vec![l],
                none.clone(),
                vec![l],
                none.clone(),
                vec![l],
                none.clone(),
                none
            ]
        );
        // Seen held, let go and pressed again before the next poll, and held on.
        typing.key_down(0x4C, true);
        typing.text('l');
        assert_eq!(typing.poll().0, [l]);
        typing.key_up(0x4C);
        typing.key_down(0x4C, true);
        typing.text('l');
        let polls: Vec<Vec<u32>> = (0..4).map(|_| typing.poll().0).collect();
        assert_eq!(polls, [vec![l], vec![], vec![l], vec![l]]);
        typing.key_up(0x4C);
        assert_eq!(typing.poll().0, [l]);
        // That poll gave it once more: a press right after it is a new one too.
        press(&mut typing);
        assert!(typing.poll().0.is_empty());
        assert_eq!(typing.poll().0, [l]);
        assert!(typing.poll().0.is_empty());
    }

    #[test]
    fn typing_carries_text_from_wm_char_and_keeps_quick_taps() {
        let mut typing = Typing::default();
        // 'a' with its WM_CHAR queued: the poll waits for the text.
        typing.key_down(0x41, true);
        assert_eq!(typing.poll().0, Vec::<u32>::new());
        typing.text('a');
        assert_eq!(typing.poll().0, vec![0x41 | ('a' as u32) << 8]);
        // A tap between two polls is still seen once.
        typing.key_up(0x41);
        typing.key_down(0x0D, false);
        typing.key_up(0x0D);
        assert_eq!(typing.poll().0, vec![0x0D, 0x41 | ('a' as u32) << 8]);
        assert_eq!(typing.poll().0, Vec::<u32>::new());
        // Text with no key (IME): one poll each.
        typing.text('é');
        typing.text('ü');
        assert_eq!(typing.poll().0, vec![VK_PACKET | ('é' as u32) << 8]);
        // Let go in between, or the second would be the first held on.
        assert_eq!(typing.poll().0, Vec::<u32>::new());
        assert_eq!(typing.poll().0, vec![VK_PACKET | ('ü' as u32) << 8]);
        // The wheel adds up until polled; raw input's is not counted again once the window
        // gave one.
        typing.wheel(120, false);
        typing.wheel(120, true);
        typing.wheel(120, false);
        assert_eq!(typing.poll().1, 240);
        typing.key_down(0x42, false);
        typing.clear();
        assert_eq!(typing.poll(), (Vec::new(), 0));
    }

    #[test]
    fn the_mouse_rests_while_held_and_resumes_without_a_jump() {
        let mut rest = MouseRest::default();
        assert_eq!(rest.apply([10, 20, 0, 0], false), [10, 20, 0, 0]);
        // Taken: the title keeps seeing where it was.
        assert_eq!(rest.apply([15, 25, 120, 0], true), [15, 25, 120, 0]);
        assert_eq!(rest.apply([500, -40, 600, 0], true), [15, 25, 120, 0]);
        // Let go: from there on, without what moved meanwhile.
        assert_eq!(rest.apply([505, -40, 600, 0], false), [15, 25, 120, 0]);
        assert_eq!(rest.apply([506, -39, 720, 0], false), [16, 26, 240, 0]);
        // Taken again: still from where it is.
        assert_eq!(rest.apply([506, -39, 720, 0], true), [16, 26, 240, 0]);
        assert_eq!(rest.apply([900, 900, 720, 0], true), [16, 26, 240, 0]);
        assert_eq!(rest.apply([900, 901, 720, 0], false), [16, 26, 240, 0]);
        assert_eq!(rest.apply([901, 902, 720, 0], false), [17, 27, 240, 0]);
    }

    fn raw_mouse(flags: u16, buttons: u16, data: i16, dx: i32, dy: i32) -> Vec<u8> {
        let mut raw = vec![0u8; 48];
        raw[24..26].copy_from_slice(&flags.to_le_bytes());
        raw[28..30].copy_from_slice(&buttons.to_le_bytes());
        raw[30..32].copy_from_slice(&data.to_le_bytes());
        raw[36..40].copy_from_slice(&dx.to_le_bytes());
        raw[40..44].copy_from_slice(&dy.to_le_bytes());
        raw
    }

    fn raw_key(vk: u16, flags: u16) -> Vec<u8> {
        let mut raw = vec![0u8; 40];
        raw[0] = 1;
        raw[24..26].copy_from_slice(&0x1Eu16.to_le_bytes());
        raw[26..28].copy_from_slice(&flags.to_le_bytes());
        raw[30..32].copy_from_slice(&vk.to_le_bytes());
        raw
    }

    #[test]
    fn raw_input_loses_presses_and_movement_but_keeps_releases() {
        // Movement, a left press and a wheel notch: all gone, the wheel for the pages.
        let mut raw = raw_mouse(0, 0x0001 | 0x0400, 120, 7, -3);
        assert_eq!(neutralise_raw(&mut raw, MOUSE_ONLY), Some(120));
        assert_eq!(raw, raw_mouse(0, 0, 0, 0, 0));
        // A release stays.
        let mut raw = raw_mouse(0, 0x0002, 0, 4, 4);
        assert_eq!(neutralise_raw(&mut raw, MOUSE_ONLY), None);
        assert_eq!(raw, raw_mouse(0, 0x0002, 0, 0, 0));
        // Without the pointer nothing changes.
        let mut raw = raw_mouse(0, 0x0001, 0, 4, 4);
        neutralise_raw(&mut raw, KEYS);
        assert_eq!(raw, raw_mouse(0, 0x0001, 0, 4, 4));
        // A key press is no key; its release stays.
        let mut raw = raw_key(0x57, 0);
        neutralise_raw(&mut raw, KEYS);
        assert_eq!(&raw[24..26], &[0, 0]);
        assert_eq!(&raw[30..32], &[0xFF, 0]);
        let mut raw = raw_key(0x57, 1);
        neutralise_raw(&mut raw, KEYS);
        assert_eq!(raw, raw_key(0x57, 1));
        // F10 with the mouse only: the runtime's menu stays shut.
        let mut raw = raw_key(VK_F10 as u16, 0);
        neutralise_raw(&mut raw, MOUSE_ONLY);
        assert_eq!(&raw[30..32], &[0xFF, 0]);
        // Too short to be raw input: left alone.
        assert_eq!(neutralise_raw(&mut [0u8; 10], BOTH), None);
    }
}
