// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the player does in the phone, read where the game's own scripts read it.
//!
//! The phone's home screen and apps report to their script on the UI event channel
//! [`CHANNEL`]: a tile or a row got the focus ([`FOCUS`], +4 the slot or row, +8 the tile's
//! app id; 0 for a row), lost it ([`FOCUS_LOST`]), and actions ([`ACTION`], +8 what): launch the
//! focused app, back, leave the home screen; for a row, the action is its choice. The script
//! reads the channel through the native `EVENTS_UI_PEEK_MESSAGE`, which calls the queue's peek
//! ([`super::code::PEEK`]) with the UI lock held. That call is replaced by [`peek`]: the record
//! the title copied out is read, and changed before the script reads it where a resource took
//! the app (its type cleared: the script does nothing with it) or a borrowed Gallery needs
//! another index.
//!
//! Ported from FasterMP's `mods/sixm/src/game_phone.rs` (pull request #325, by RoxiiCz). Changed
//! for ROME VI: the stock phone under a resource's page is held back first ([`under`], after
//! FasterMP's commit `b13277b6`).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use super::{code, gallery, home, screens, under};
use crate::image::Image;

/// The phone's UI event channel, and its record types.
pub const CHANNEL: u32 = 0xC44A_10D7;
pub const FOCUS: u32 = 0x9847_50E7;
pub const FOCUS_LOST: u32 = 0xDA4D_50F6;
pub const ACTION: u32 = 0xB841_988C;
/// What an action is, for the home screen's: launch the focused app, back, leave.
pub const LAUNCH: u32 = 0xE15D_E0A1;
pub const BACK: u32 = 0x728E_4B44;
pub const EXIT: u32 = 0xDE4D_21CB;
/// Where a record's fields sit: its type, its index, its hash.
const RECORD_TYPE: usize = 0;
const RECORD_INDEX: usize = 4;
const RECORD_HASH: usize = 8;
/// The low byte of the peek's result: whether a record was copied out.
const FOUND: u64 = 0xFF;
/// The events kept until the client reads them; older ones are dropped.
const KEPT: usize = 64;

/// What a record of the channel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raw {
    /// A home tile got the focus.
    Focus,
    /// A home tile lost it.
    Lost,
    /// A stock app or one of ours opened.
    Launch,
    /// A launch of an app a resource took: the game opened nothing.
    Taken,
    Back,
    /// The home screen was left (the phone put away).
    Exit,
    /// A row inside an open app got the focus.
    Row,
    /// A row inside an open app was chosen.
    Select,
    /// Anything else on the channel.
    Other,
}

/// What decides a record: apps taken, the home grid's tiles, apps whose choices are captured
/// (the script does not see them), and apps whose row 1 opens their list page.
pub struct Rules<'a> {
    pub taken: &'a dyn Fn(u32) -> bool,
    pub tile: &'a dyn Fn(u32) -> bool,
    pub captured: &'a dyn Fn(u32) -> bool,
    pub list: &'a dyn Fn(u32) -> bool,
}

/// The phone's state between records: the focused home tile and the app open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub focused: u32,
    pub in_app: bool,
    /// The app opened last (0 on the home screen).
    pub open: u32,
    /// On the open app's list page.
    pub list: bool,
}

/// The row of a Settings screen's list page that opens it.
const LIST_ROW: u32 = 1;

/// One record of the channel: what it is, the app it is about, whether to clear its type (the
/// script then does nothing with it), and the state after it.
pub fn classify(seen: Seen, raw: [u32; 3], rules: &Rules) -> (Raw, u32, bool, Seen) {
    let [kind, index, hash] = raw;
    let mut next = seen;
    let (what, app, clear) = match (kind, hash) {
        // A focus on a tile of the home grid; anything else is a row of an open app.
        (FOCUS, hash) if hash != 0 && (rules.tile)(hash) => {
            next = Seen {
                focused: hash,
                ..Seen::default()
            };
            (Raw::Focus, hash, false)
        }
        (FOCUS, _) => {
            next.in_app = true;
            (Raw::Row, seen.open, false)
        }
        (FOCUS_LOST, hash) => (Raw::Lost, hash, false),
        (ACTION, LAUNCH) if !seen.in_app && seen.focused != 0 => {
            if (rules.taken)(seen.focused) {
                (Raw::Taken, seen.focused, true)
            } else {
                next.in_app = true;
                next.open = seen.focused;
                next.list = false;
                (Raw::Launch, seen.focused, false)
            }
        }
        (ACTION, BACK) => {
            next.list = false;
            (Raw::Back, seen.open, false)
        }
        (ACTION, EXIT) => {
            next = Seen::default();
            (Raw::Exit, 0, false)
        }
        // Row 1 of an app with a list opens it: the game shows the page.
        (ACTION, _)
            if seen.in_app
                && seen.open != 0
                && !seen.list
                && index == LIST_ROW
                && (rules.list)(seen.open) =>
        {
            next.list = true;
            (Raw::Select, seen.open, false)
        }
        (ACTION, _) if seen.in_app && seen.open != 0 => {
            (Raw::Select, seen.open, (rules.captured)(seen.open))
        }
        _ => (Raw::Other, hash, false),
    };
    (what, app, clear, next)
}

/// What the player did, as the client reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Opened,
    Selected,
    Highlighted,
    Back,
    Closed,
}

/// An event for the client: about a stock app (`stock`, its tile id) or one of ours (`key`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: Kind,
    pub stock: u32,
    pub key: u32,
    /// The row (a Settings screen's, as the resource counts them), album or photo.
    pub row: u32,
    pub list: bool,
    /// In a borrowed Gallery, the album a chosen photo is in.
    pub album: Option<u32>,
}

static FOCUSED: AtomicU32 = AtomicU32::new(0);
static IN_APP: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicU32 = AtomicU32::new(0);
static LIST: AtomicBool = AtomicBool::new(false);
/// Whether the open app's list page has our rows.
static LIST_FILLED: AtomicBool = AtomicBool::new(false);
/// The peek the call went to.
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());

/// The app opened last (0 on the home screen).
pub(super) fn open_app() -> u32 {
    OPEN.load(Ordering::Acquire)
}

/// Whether our rows are on the open app's list page.
pub(super) fn list_filled() -> bool {
    LIST_FILLED.load(Ordering::Acquire)
}

/// The events since the last call.
pub(super) fn take() -> Vec<Event> {
    EVENTS
        .lock()
        .map(|mut events| events.drain(..).collect())
        .unwrap_or_default()
}

/// The event for the client a record makes, if any: about a stock app or one of ours.
fn event(raw: Raw, app: u32, index: u32, list: bool, album: Option<u32>) -> Option<Event> {
    let kind = match raw {
        Raw::Launch | Raw::Taken => Kind::Opened,
        Raw::Select => Kind::Selected,
        Raw::Row => Kind::Highlighted,
        Raw::Back => Kind::Back,
        _ => return None,
    };
    let (stock, key) = match home::key_of(app) {
        Some(key) => (0, key),
        // Of a stock app, only its opening: what it does inside stays the game's.
        None if code::STOCK_APPS.contains(&app) && kind == Kind::Opened => (app, 0),
        None => return None,
    };
    let row = if key != 0 && !list {
        screens::row_of(app, index)?
    } else {
        index
    };
    Some(Event {
        kind,
        stock,
        key,
        row,
        list,
        album,
    })
}

fn push(event: Event) {
    // Never wait here: a busy list loses the event, not the frame.
    if let Ok(mut events) = EVENTS.try_lock() {
        if events.len() == KEPT {
            events.pop_front();
        }
        events.push_back(event);
    }
}

/// The record the peek copied out, on the game's thread with the UI lock held: no natives, no
/// waiting on a lock.
///
/// # Safety
/// `record` is the record the peek just filled: 24 bytes.
unsafe fn seen(record: *mut u8) {
    // SAFETY: the record's fields, ours to read.
    let raw = unsafe {
        [
            record.add(RECORD_TYPE).cast::<u32>().read_unaligned(),
            record.add(RECORD_INDEX).cast::<u32>().read_unaligned(),
            record.add(RECORD_HASH).cast::<u32>().read_unaligned(),
        ]
    };
    let before = Seen {
        focused: FOCUSED.load(Ordering::Acquire),
        in_app: IN_APP.load(Ordering::Acquire),
        open: OPEN.load(Ordering::Acquire),
        list: LIST.load(Ordering::Acquire),
    };
    // A focus on a tile that opens a stock screen names our app.
    let raw = home::translate(raw);
    // Under a resource's page on the phone's screen: held back, or naming the app kept there.
    let (held, clear_under) = under::record(before, raw);
    if held != raw {
        // SAFETY: the record's index and hash, ours to change before the script reads them.
        unsafe {
            record
                .add(RECORD_INDEX)
                .cast::<u32>()
                .write_unaligned(held[1]);
            record
                .add(RECORD_HASH)
                .cast::<u32>()
                .write_unaligned(held[2]);
        }
    }
    let raw = held;
    home::phone_event(raw);
    let rules = Rules {
        taken: &home::is_taken,
        tile: &home::is_tile,
        captured: &home::is_captured,
        list: &screens::has_list,
    };
    let (what, app, clear, after) = classify(before, raw, &rules);
    let clear = clear || clear_under;
    under::after(before, after);
    let (index, album) = gallery::event(what, before.open, after.open, raw[1]);
    if let Some(index) = index {
        // SAFETY: the record's index, ours to change before the script reads it.
        unsafe {
            record
                .add(RECORD_INDEX)
                .cast::<u32>()
                .write_unaligned(index)
        };
    }
    if clear {
        // SAFETY: the record's type, ours to change before the script reads it.
        unsafe { record.add(RECORD_TYPE).cast::<u32>().write_unaligned(0) };
    }
    FOCUSED.store(after.focused, Ordering::Release);
    IN_APP.store(after.in_app, Ordering::Release);
    OPEN.store(after.open, Ordering::Release);
    LIST.store(after.list, Ordering::Release);
    // The page is built when its first row gets the focus: our rows then.
    if after.list && what == Raw::Row && !LIST_FILLED.swap(true, Ordering::AcqRel) {
        screens::list_page(after.open, true);
    }
    if before.list && !after.list && LIST_FILLED.swap(false, Ordering::AcqRel) {
        screens::list_page(before.open, false);
    }
    if after.open != before.open {
        screens::screen(before.open, false);
        screens::screen(after.open, true);
        if let Some(event) = closed(before.open) {
            push(event);
        }
    }
    let on_list = before.list && matches!(what, Raw::Row | Raw::Select | Raw::Back);
    if let Some(event) = event(what, app, raw[1], on_list, album) {
        push(event);
    }
}

/// The event that `app` was left, if it is one the client hears of.
fn closed(app: u32) -> Option<Event> {
    let (stock, key) = match home::key_of(app) {
        Some(key) => (0, key),
        None if code::STOCK_APPS.contains(&app) => (app, 0),
        None => return None,
    };
    Some(Event {
        kind: Kind::Closed,
        stock,
        key,
        row: 0,
        list: false,
        album: None,
    })
}

/// The peek as the native calls it: `rax` is handed back whole.
extern "system" fn peek(channel: u32, record: *mut u8) -> u64 {
    // SAFETY: set to the title's peek before the call was pointed here.
    let original: extern "system" fn(u32, *mut u8) -> u64 =
        unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    let got = original(channel, record);
    if got & FOUND != 0 && !record.is_null() && channel == CHANNEL && HOOKED.load(Ordering::Acquire)
    {
        // SAFETY: the record the peek reported filled.
        let _ = std::panic::catch_unwind(|| unsafe { seen(record) });
    }
    got
}

/// The native's call of the peek goes to [`peek`]. At attach only.
pub(super) fn install(image: &Image) -> Result<(), String> {
    let site = image.at(code::PEEK_CALL.rva);
    let target = image.at(code::PEEK.rva);
    ORIGINAL.store(target as usize, Ordering::Release);
    HOOKED.store(true, Ordering::Release);
    // SAFETY: the runtime checks the call at the site goes to the peek; the replacement takes
    // the peek's arguments and gives its result.
    let answer = unsafe { (image.host().replace)(site, target, peek as *const () as u64) };
    if answer != 0 {
        HOOKED.store(false, Ordering::Release);
        return Err(format!(
            "the peek's call is not replaced (the runtime answered {answer})"
        ));
    }
    Ok(())
}
