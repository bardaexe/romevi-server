// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own HUD notices: the banner, the big message, the tip, the toast and the card,
//! posted through the title's message manager with a resource's words.
//!
//! A notice is a record the title allocates and builds with its kind's own constructor; the
//! header and the words are filled in, and the manager's queue takes it (it runs the kind's
//! filter, gives it an id and frees a refused one). All of it runs under the script native lock.
//! `_CLEAR_MESSAGE_REQUEST(type, id)` takes one down early (the client calls it).
//!
//! Ported from SixM (`mods/sixm/src/game_notice.rs`, GPL-3.0-or-later); the addresses, record
//! sizes and field offsets come from VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0,
//! MIT), which saw all five kinds drawing on this build. Every function is compared with its
//! bytes before the first call; a game whose bytes differ posts nothing.

use std::sync::OnceLock;

use super::code::{self, Code};
use super::{
    ALLOCATE, NOTICE_BANNER, NOTICE_BIG, NOTICE_CARD, NOTICE_MANAGER, NOTICE_POST,
    NOTICE_SET_STRING, NOTICE_TIP, NOTICE_TOAST,
};
use crate::image::Image;

/// The record header: category, buttons, two sounds, type, seconds.
const CATEGORY: usize = 0x34;
const BUTTONS: usize = 0x38;
const SOUND_A: usize = 0x3C;
const SOUND_B: usize = 0x40;
const TYPE: usize = 0x48;
const SECONDS: usize = 0x4C;

/// The longest a notice is asked to stay, in seconds.
pub const MOST_SECONDS: f32 = 30.0;
/// Bytes of words a field takes.
pub const MOST_TEXT: usize = 200;

/// A kind of notice: its name, type, record size, default seconds, category, its constructor
/// and where its words go (the first line, and the one under it).
#[derive(Debug)]
pub struct Kind {
    pub name: &'static str,
    pub ty: u32,
    size: u64,
    pub seconds: f32,
    category: u32,
    ctor: &'static Code,
    title_at: usize,
    line_at: Option<usize>,
    /// With one field: whether the title, when given, goes there rather than the line.
    title_first: bool,
}

pub const KINDS: [Kind; 5] = [
    // The wide band across the screen, with a title.
    Kind {
        name: "banner",
        ty: 0,
        size: 0xD8,
        seconds: 4.0,
        category: 0xB603_BEDA,
        ctor: &NOTICE_BANNER,
        title_at: 0xD0,
        line_at: None,
        title_first: true,
    },
    // The big headline in the middle, with a line under it.
    Kind {
        name: "big",
        ty: 1,
        size: 0x70,
        seconds: 4.0,
        category: 0,
        ctor: &NOTICE_BIG,
        title_at: 0x60,
        line_at: Some(0x58),
        title_first: false,
    },
    // The help tip.
    Kind {
        name: "tip",
        ty: 4,
        size: 0x68,
        seconds: 7.5,
        category: 0xEDE1_1BCF,
        ctor: &NOTICE_TIP,
        title_at: 0x60,
        line_at: None,
        title_first: false,
    },
    // The small message at the side.
    Kind {
        name: "toast",
        ty: 11,
        size: 0x68,
        seconds: 5.0,
        category: 0,
        ctor: &NOTICE_TOAST,
        title_at: 0x60,
        line_at: None,
        title_first: false,
    },
    // A card with a title and a line.
    Kind {
        name: "card",
        ty: 12,
        size: 0xC8,
        seconds: 5.0,
        category: 0x3310_4E7C,
        ctor: &NOTICE_CARD,
        title_at: 0x98,
        line_at: Some(0xA8),
        title_first: false,
    },
];

/// The kind of this name.
pub fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.name == name)
}

/// Whether this game's notice functions are where they are expected (checked once).
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let mut codes = vec![&NOTICE_MANAGER, &NOTICE_POST, &ALLOCATE, &NOTICE_SET_STRING];
        codes.extend(KINDS.iter().map(|kind| kind.ctor));
        code::all_hold(image, &codes)
    })
}

/// What a kind shows, given a title and a line: the kinds with one field show the line there
/// (or the title when there is no line; the banner the title when there is one); the kinds with
/// two put the title first. None when nothing would show.
pub fn fields(kind: &Kind, title: &str, line: &str) -> Option<(String, String)> {
    let (title, line) = (title.trim(), line.trim());
    let (first, second) = match kind.line_at {
        None if kind.title_first && !title.is_empty() => (title, ""),
        None if !line.is_empty() => (line, ""),
        None => (title, ""),
        Some(_) if title.is_empty() => (line, ""),
        Some(_) => (title, line),
    };
    (!first.is_empty()).then(|| (first.to_owned(), second.to_owned()))
}

/// How long a notice is asked to stay: `seconds` when given and sensible (at most
/// [`MOST_SECONDS`]), else the kind's own.
pub fn seconds(kind: &Kind, seconds: Option<f32>) -> f32 {
    seconds
        .filter(|s| s.is_finite() && *s > 0.0)
        .map_or(kind.seconds, |s| s.min(MOST_SECONDS))
}

/// Post a notice; its id, or none when the game has no manager or refused it.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn post(
    image: &Image,
    kind: &Kind,
    title: &str,
    line: &str,
    seconds: Option<f32>,
) -> Option<u32> {
    if !supported(image) {
        return None;
    }
    let (first, second) = fields(kind, title, line)?;
    let (first, second) = (
        super::words(&first, MOST_TEXT),
        super::words(&second, MOST_TEXT),
    );
    let seconds = self::seconds(kind, seconds);
    code::first_use(kind.ctor);
    let at = |code: &Code| image.at(code.rva) as usize;
    let (manager, allocate, construct, set_string, post) = (
        at(&NOTICE_MANAGER),
        at(&ALLOCATE),
        at(kind.ctor),
        at(&NOTICE_SET_STRING),
        at(&NOTICE_POST),
    );
    let mut id = 0u32;
    let mut body = || {
        // SAFETY: every function was checked against its bytes; the record is the title's own,
        // of its kind's size, built by its own constructor before any field is written; the
        // strings outlive the calls (the setter copies them).
        unsafe {
            let manager: unsafe extern "C" fn() -> usize = std::mem::transmute(manager);
            let allocate: unsafe extern "C" fn(u64) -> usize = std::mem::transmute(allocate);
            let construct: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(construct);
            let set_string: unsafe extern "C" fn(usize, *const std::ffi::c_char) =
                std::mem::transmute(set_string);
            let post: unsafe extern "C" fn(usize, u32, usize) -> u32 = std::mem::transmute(post);
            let m = manager();
            if m == 0 {
                return;
            }
            let record = allocate(kind.size);
            if record == 0 {
                return;
            }
            construct(record);
            let put = |at: usize, value: u32| ((record + at) as *mut u32).write_unaligned(value);
            put(CATEGORY, kind.category);
            put(BUTTONS, 0);
            put(SOUND_A, 0);
            put(SOUND_B, 0);
            put(TYPE, kind.ty);
            ((record + SECONDS) as *mut f32).write_unaligned(seconds);
            set_string(record + kind.title_at, first.as_ptr());
            if let Some(at) = kind.line_at
                && !second.is_empty()
            {
                set_string(record + at, second.as_ptr());
            }
            // The queue owns the record from here, and frees it if refused.
            id = post(m, kind.ty, record);
        }
    };
    // SAFETY: the caller's promise; the body calls only the checked functions.
    let ran = unsafe { super::under_native_lock(image, "posting a notice", &mut body) };
    (ran && id != 0).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_words_inside_its_record() {
        for kind in &KINDS {
            // A string field is 8 bytes (the setter fills it).
            assert!(kind.title_at + 8 <= kind.size as usize, "{}", kind.name);
            assert!(
                kind.line_at.is_none_or(|at| at + 8 <= kind.size as usize),
                "{}",
                kind.name
            );
            assert!(SECONDS + 4 <= kind.size as usize);
        }
        assert_eq!(kind("toast").unwrap().ty, 11);
        assert!(kind("popup").is_none());
    }

    #[test]
    fn a_kind_with_one_field_shows_the_line_and_one_with_two_shows_both() {
        let toast = kind("toast").unwrap();
        let card = kind("card").unwrap();
        assert_eq!(
            fields(toast, "", "Hello"),
            Some(("Hello".into(), String::new()))
        );
        assert_eq!(
            fields(toast, "Title", ""),
            Some(("Title".into(), String::new()))
        );
        assert_eq!(
            fields(card, "Garage", "Sold"),
            Some(("Garage".into(), "Sold".into()))
        );
        assert_eq!(
            fields(card, " ", "Sold"),
            Some(("Sold".into(), String::new()))
        );
        assert_eq!(fields(card, "", " "), None);
        let banner = kind("banner").unwrap();
        assert_eq!(
            fields(banner, "Wasted", "You died"),
            Some(("Wasted".into(), String::new()))
        );
        assert_eq!(
            fields(banner, "", "You died"),
            Some(("You died".into(), String::new()))
        );
    }

    #[test]
    fn a_notice_stays_its_kinds_time_or_what_was_asked_up_to_thirty_seconds() {
        let tip = kind("tip").unwrap();
        assert_eq!(seconds(tip, None), 7.5);
        assert_eq!(seconds(tip, Some(2.0)), 2.0);
        assert_eq!(seconds(tip, Some(90.0)), MOST_SECONDS);
        assert_eq!(seconds(tip, Some(f32::NAN)), 7.5);
        assert_eq!(seconds(tip, Some(-1.0)), 7.5);
    }

    #[test]
    fn words_lose_control_characters_and_stop_at_a_character() {
        assert_eq!(
            super::super::words("GO\0!\n", MOST_TEXT).to_str().unwrap(),
            "GO!"
        );
        let long = "é".repeat(150);
        let cut = super::super::words(&long, MOST_TEXT);
        assert!(cut.as_bytes().len() <= MOST_TEXT);
        assert!(cut.to_str().is_ok());
    }
}
