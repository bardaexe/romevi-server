// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game runtime's input poll (`romevi_input_v1`): the mouse and keyboard to the pages, Escape
//! held to take them back, and the keys in-game functions read.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use romevi_nui::ipc::{PHONE_VIEW, ToHost};

use super::process::{Nui, nui};
use super::world_input::{Pointing, World};
use crate::platform::phone_apps;

/// What the runtime gives each poll (`romevi_input_v1`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Input {
    pub size: u32,
    pub version: u32,
    pub keys: *const u32,
    pub count: usize,
    pub flags: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub wheel: i32,
    pub dpi: u32,
}

// The runtime's ABI: 56 bytes.
const _: () = assert!(std::mem::size_of::<Input>() == 56);

/// The pad, which a runtime may put right after the poll: buttons, and the sticks from -1 to 1 (up and
/// right positive).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub buttons: u32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub spare: u32,
}

// The runtime's ABI: 24 bytes after the poll's 56.
const _: () = assert!(std::mem::size_of::<Pad>() == 24);

/// The answer to `romevi_input_v1`: a page has the keyboard (the game gets no keys) ...
pub const KEYBOARD: u32 = 1;

/// ... a page has the mouse (the game's camera rests and the cursor shows).
pub const POINTER: u32 = 2;

/// What the runtime's last poll said, to tell what changed.
#[derive(Default)]
pub(super) struct Polled {
    pub(super) size: (u32, u32),
    /// Where the mouse was last said to be, in the pixels of the pages that heard it.
    pub(super) pointer: Option<(f32, f32)>,
    /// The keys and mouse buttons held, with what each key types.
    pub(super) held: BTreeMap<u32, Option<char>>,
    /// Keys that were down before a page had the keyboard ([`kept_from_page`]).
    pub(super) before: BTreeSet<u32>,
    /// Keys held while a page had the keyboard ([`kept_from_game`]).
    kept: BTreeSet<u32>,
    /// The keys log said they are kept from the game.
    told_kept: bool,
    escape: EscapeHold,
    /// Escape was down at the last poll: in an app of the phone it is back, once a press.
    phone_back: bool,
    /// The mouse on a page in the world.
    pub(super) world: Pointing,
}

/// Escape (its virtual key).
pub(super) const ESCAPE: u32 = 0x1B;

/// A key the runtime passes: its virtual key in the low byte, the character it types above.
pub const KEY_CODE: u32 = 0xff;
const TYPED_SHIFT: u32 = 8;

/// The mouse buttons' virtual keys: left, right and middle.
pub(crate) const LEFT_BUTTON: u32 = 1;
pub(crate) const RIGHT_BUTTON: u32 = 2;
pub(crate) const MIDDLE_BUTTON: u32 = 4;

/// The most keys read from one poll.
const MAX_KEYS: usize = 512;

/// A wheel notch, in the runtime's units, and the pixels it scrolls a page.
const WHEEL_NOTCH: f32 = 120.0;
pub(crate) const NOTCH_PIXELS: f32 = 100.0;

/// What a key of the runtime's types: its character, unless that is a control character.
pub(crate) fn typed(key: u32) -> Option<char> {
    char::from_u32(key >> TYPED_SHIFT).filter(|c| !c.is_control())
}

/// The pixels a page scrolls for `wheel`, in the runtime's units.
pub(crate) fn scrolled(wheel: i32) -> f32 {
    wheel as f32 * (NOTCH_PIXELS / WHEEL_NOTCH)
}

/// Escape held this long takes the keyboard and mouse back from the server's pages.
pub const ESCAPE_HOLD: Duration = Duration::from_secs(5);

/// Escape held while a page has the focus, counted from when it went down: held for
/// [`ESCAPE_HOLD`], the player takes the keyboard and mouse back. Let go sooner, it starts over.
#[derive(Default)]
pub(super) struct EscapeHold {
    since: Option<Instant>,
}

impl EscapeHold {
    /// One poll: whether Escape is `held` (and reaches the pages), whether a page has the focus.
    /// True once a hold reaches [`ESCAPE_HOLD`]; then the hold starts over.
    pub(super) fn poll(&mut self, held: bool, focused: bool, now: Instant) -> bool {
        if !held || !focused {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) >= ESCAPE_HOLD {
            self.since = None;
            return true;
        }
        false
    }
}

/// The keys a page had stay away from the game until they are let go: a page that closes on
/// Escape or Enter loses the keyboard while the key is still down, and the game would take it
/// as a fresh press (its pause menu, its jump). While a page has the keyboard the keys held are
/// noted; after, true while any of those is still held. Mouse buttons are the mouse's.
pub(super) fn kept_from_game(polled: &mut Polled, keyboard: bool, keys: &[u32]) -> bool {
    let held: BTreeSet<u32> = keys
        .iter()
        .map(|key| key & KEY_CODE)
        .filter(|code| *code != 0 && !is_button(*code))
        .collect();
    if keyboard {
        polled.kept = held;
        return false;
    }
    polled.kept.retain(|code| held.contains(code));
    !polled.kept.is_empty()
}

/// The keys for the page that has the keyboard. In an app of the phone (`in_phone`) Escape is not
/// one of them: it is back, once a press.
fn phone_keys<'a>(
    polled: &mut Polled,
    keys: &'a [u32],
    escape: bool,
    in_phone: bool,
) -> Cow<'a, [u32]> {
    let pressed = escape && !std::mem::replace(&mut polled.phone_back, escape);
    phone_apps::holds_escape(escape && in_phone);
    if !in_phone {
        return Cow::Borrowed(keys);
    }
    if pressed {
        phone_apps::pressed_back(1);
    }
    let others = keys.iter().copied();
    others.filter(|key| key & KEY_CODE != ESCAPE).collect()
}

/// The keys that stay away from the pages until they are let go: a page that is given the keyboard
/// on a key press (a chat on T) gets it while that key is still down, and would type it. The keys
/// held while no page has the keyboard are noted; after, those of them that are still held.
fn kept_from_page<'a>(
    before: &'a mut BTreeSet<u32>,
    keyboard: bool,
    keys: &[u32],
) -> &'a BTreeSet<u32> {
    let held: BTreeSet<u32> = keys.iter().map(|key| key & KEY_CODE).collect();
    if keyboard {
        before.retain(|code| held.contains(code));
    } else {
        *before = held;
    }
    before
}

/// Where the mouse points, for the pages that have it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum At {
    /// The pages over the screen: where it is on the screen.
    Screen,
    /// A page in the world: this pixel of it, or none of it.
    Page(Option<(f32, f32)>),
}

/// Whether virtual key `code` is one of the mouse's buttons the pages hear.
pub(super) fn is_button(code: u32) -> bool {
    matches!(code, LEFT_BUTTON | RIGHT_BUTTON | MIDDLE_BUTTON)
}

/// Key or button `code` went down or up, as the host's word.
pub(super) fn word(code: u32, down: bool, text: Option<char>) -> ToHost {
    match code {
        LEFT_BUTTON => ToHost::MouseButton { button: 0, down },
        MIDDLE_BUTTON => ToHost::MouseButton { button: 1, down },
        RIGHT_BUTTON => ToHost::MouseButton { button: 2, down },
        _ => ToHost::Key {
            key: code,
            down,
            text: text.map(String::from),
        },
    }
}

/// The mouse's moves and its wheel, for the pages that have it.
fn moved(polled: &mut Polled, input: &Input, at: At, out: &mut Vec<ToHost>) {
    let pointer = match at {
        At::Screen => (input.x >= 0 && input.y >= 0).then_some((input.x as f32, input.y as f32)),
        At::Page(point) => point,
    };
    if let Some((x, y)) = pointer {
        if polled.pointer != pointer {
            polled.pointer = pointer;
            out.push(ToHost::MouseMove { x, y });
        }
    } else if at != At::Screen && polled.pointer.take().is_some() {
        out.push(ToHost::MouseLeave);
    }
    if input.wheel != 0 && (at == At::Screen || pointer.is_some()) {
        // A notch (120) scrolls a page about a hundred pixels.
        out.push(ToHost::Wheel {
            delta: scrolled(input.wheel),
        });
    }
}

/// What changed between two polls, as words for the host. Keys are Windows virtual keys with
/// the character they type above bit 8; 1, 2 and 4 are the mouse buttons.
pub(super) fn changes(
    polled: &mut Polled,
    input: &Input,
    keys: &[u32],
    focus: (bool, bool),
    at: At,
) -> Vec<ToHost> {
    let mut out = Vec::new();
    let (keyboard, cursor) = focus;
    if input.width != 0 && input.height != 0 && polled.size != (input.width, input.height) {
        polled.size = (input.width, input.height);
        out.push(ToHost::Resize {
            width: input.width,
            height: input.height,
        });
    }
    // Not in front, or the runtime's own menu is open: the pages get nothing, and let go.
    let blocked = input.flags != 0;
    if cursor && !blocked {
        moved(polled, input, at, &mut out);
    }
    if let At::Page(point) = at {
        polled.missed(keys, point.is_some() && !blocked);
    }
    let before = kept_from_page(&mut polled.before, keyboard, keys);
    let mut held = BTreeMap::new();
    if !blocked {
        for key in keys {
            let code = key & KEY_CODE;
            let button = is_button(code);
            let missed = at != At::Screen && polled.world.missed.contains(&code);
            if (button && cursor && !missed)
                || (!button && keyboard && code != 0 && !before.contains(&code))
            {
                held.insert(code, typed(*key));
            }
        }
    }
    for (code, text) in &polled.held {
        if !held.contains_key(code) {
            out.push(word(*code, false, *text));
        }
    }
    for (code, text) in &held {
        if !polled.held.contains_key(code) {
            out.push(word(*code, true, *text));
        }
    }
    polled.held = held;
    out
}

/// The keys and mouse buttons of one poll, by virtual key, and whether the game is not in front
/// or its menu is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub codes: Vec<u32>,
    pub blocked: bool,
}

/// The runtime's poll and the keys in it; none when it is not one this game reads.
///
/// # Safety
/// `input` is null, or valid while what this returns is used, and `input.keys` points to
/// `input.count` values.
pub(crate) unsafe fn keys_of<'a>(input: *const Input) -> Option<(&'a Input, &'a [u32])> {
    if input.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    let input = unsafe { &*input };
    if (input.size as usize) < std::mem::size_of::<Input>() || input.version != 1 {
        return None;
    }
    if input.keys.is_null() || input.count == 0 {
        return Some((input, &[]));
    }
    // SAFETY: the caller's contract; at most 512 are read.
    let keys = unsafe { std::slice::from_raw_parts(input.keys, input.count.min(MAX_KEYS)) };
    Some((input, keys))
}

/// The flags of the runtime's poll: none when the poll is not one this game reads.
///
/// # Safety
/// As [`input`].
pub unsafe fn flags(input: *const Input) -> Option<u32> {
    // SAFETY: the caller's contract.
    let (input, _) = unsafe { keys_of(input) }?;
    Some(input.flags)
}

/// The keys of the runtime's poll, for in-game functions (`crate::ingame::mailbox`): none while the
/// game is not in front or its menu is open, or a page has the keyboard (`taken`, what
/// [`input`] answered). Returns what the poll held, for the talk key; none when the poll is not
/// one this game reads.
///
/// # Safety
/// As [`input`].
pub unsafe fn keys_for_functions(input: *const Input, taken: u32) -> Option<Held> {
    // SAFETY: the caller's contract.
    let (input, keys) = unsafe { keys_of(input) }?;
    crate::ingame::mailbox::input(keys, input.flags != 0 || taken & KEYBOARD != 0);
    crate::prompts::keys_used(keys, input.x, input.y, input.wheel);
    Some(Held {
        codes: keys.iter().map(|key| key & KEY_CODE).collect(),
        blocked: input.flags != 0,
    })
}

/// The runtime's poll: take the input, and say who has it ([`KEYBOARD`], [`POINTER`]).
///
/// # Safety
/// `input` is valid for the call and `input.keys` points to `input.count` values.
pub unsafe fn input(input: *const Input) -> u32 {
    let Some(nui) = nui() else { return 0 };
    crate::pages::stats::polled();
    // SAFETY: the caller's contract.
    let Some((input, keys)) = (unsafe { keys_of(input) }) else {
        return 0;
    };
    nui.poll(
        input,
        keys,
        Drawn {
            screen: crate::pages::compose::drawn_lately(),
            world: crate::pages::compose::world_seen(),
        },
        Instant::now(),
    )
}

/// Which pages are being drawn at a poll.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Drawn {
    /// Those over the screen.
    pub(super) screen: bool,
    /// Those in the world, and what they are seen from.
    pub(super) world: Option<World>,
}

impl Nui {
    /// One poll at `now`: the input to the pages that have the focus, and who has it.
    /// `drawn`: the pages being drawn into the game's frames.
    pub(super) fn poll(&self, input: &Input, keys: &[u32], drawn: Drawn, now: Instant) -> u32 {
        let Ok(mut polled) = self.polled.lock() else {
            return 0;
        };
        // Escape held for a while takes the keyboard and mouse back from the pages, whatever they
        // show (a page that took the focus and shows nothing cannot hold the player). A short
        // press reaches the page as any key does.
        let escape = input.flags == 0 && keys.iter().any(|key| key & KEY_CODE == ESCAPE);
        if polled.escape.poll(escape, self.focused(), now) {
            self.let_go(now);
        }
        // Pages that are not being drawn over the game (none to show, or the runtime cannot draw
        // them) hold nothing, whatever their focus; nor do pages whose host does not take the input
        // (it starts, hangs or is gone).
        let view = self.focused_view();
        let drawn_now = match view {
            // An app's page in the phone is there while the phone is in the hand.
            Some(PHONE_VIEW) => crate::platform::phone_screen::out(),
            Some(_) => drawn.world.is_some(),
            None => drawn.screen,
        };
        let focus = if drawn_now && self.answers.load(Ordering::Acquire) {
            (
                self.focus.keys.load(Ordering::Acquire),
                self.focus.cursor.load(Ordering::Acquire),
            )
        } else {
            (false, false)
        };
        let all = keys;
        let keys = &*phone_keys(
            &mut polled,
            all,
            escape,
            view == Some(PHONE_VIEW) && focus.0,
        );
        let to = view.filter(|_| focus.0).map(|view| (view, focus.1));
        let mut words = polled.turn_to(to, keys);
        let at = polled.points_at(input, drawn.world);
        words.extend(changes(&mut polled, input, keys, focus, at));
        for message in words {
            if matches!(message, ToHost::Key { down: true, .. }) {
                self.pressed.fetch_add(1, Ordering::AcqRel);
            }
            self.send(message);
        }
        let kept = kept_from_game(&mut polled, focus.0, all) && input.flags == 0;
        if kept && !polled.told_kept && crate::platform::settings::keys_log() {
            tracing::info!(
                "keys: the page let go of the keyboard; the game gets it once {} {} let go",
                polled
                    .kept
                    .iter()
                    .map(|code| format!("0x{code:02X}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                if polled.kept.len() == 1 { "is" } else { "are" }
            );
        }
        polled.told_kept = kept;
        (if focus.0 || kept { KEYBOARD } else { 0 }) | (if focus.1 { POINTER } else { 0 })
    }
}
