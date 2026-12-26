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
//! bytes before the first call; a game whose bytes differ posts nothing. Which kind has room for a
//! text is `notice_fit`.

use std::ffi::CString;
use std::sync::OnceLock;

use super::code::{self, Code};
use super::notice_fit::{self, Rooms};
use super::{
    ALLOCATE, NOTICE_BANNER, NOTICE_BIG, NOTICE_CARD, NOTICE_MANAGER, NOTICE_POST,
    NOTICE_SET_STRING, NOTICE_TIP, NOTICE_TOAST, TEXT_SIZE,
};
use crate::image::Image;

pub use super::notice_fit::Shown;

/// The record header: category, buttons, two sounds, type, seconds.
const CATEGORY: usize = 0x34;
const BUTTONS: usize = 0x38;
const SOUND_A: usize = 0x3C;
const SOUND_B: usize = 0x40;
const TYPE: usize = 0x48;
const SECONDS: usize = 0x4C;

/// The longest a notice is asked to stay, in seconds.
pub const MOST_SECONDS: f32 = 30.0;
/// Bytes of words a field takes: 200 letters of any language, with marks. (The game's own longest
/// tip has 433 letters.)
pub const MOST_TEXT: usize = 1000;

/// A kind of notice: its name, type, record size, default seconds, category, its constructor
/// and where its words go (the first line, and the one under it).
#[derive(Debug)]
pub struct Kind {
    pub name: &'static str,
    pub ty: u32,
    size: u64,
    pub seconds: f32,
    pub category: u32,
    ctor: &'static Code,
    title_at: Option<usize>,
    line_at: Option<usize>,
}

pub const KINDS: [Kind; 5] = [
    // The name of a place as the player comes there (`areaname_feedcat_general`): one line.
    Kind {
        name: "banner",
        ty: 0,
        size: 0xD8,
        seconds: 4.0,
        category: 0xB603_BEDA,
        ctor: &NOTICE_BANNER,
        title_at: Some(0xD0),
        line_at: None,
    },
    // The big headline in the middle, with a line under it.
    Kind {
        name: "big",
        ty: 1,
        size: 0x70,
        seconds: 4.0,
        category: 0,
        ctor: &NOTICE_BIG,
        title_at: Some(0x60),
        line_at: Some(0x58),
    },
    // The game's help box, top left (`help_feedcat_general`): as many lines as the text takes.
    Kind {
        name: "tip",
        ty: 4,
        size: 0x68,
        seconds: 7.5,
        category: 0xEDE1_1BCF,
        ctor: &NOTICE_TIP,
        title_at: None,
        line_at: Some(0x60),
    },
    // A line of the feed at the right (`ticker_feedcat_general`): as many lines as the text takes.
    Kind {
        name: "toast",
        ty: 11,
        size: 0x68,
        seconds: 5.0,
        category: 0xBC0D_EBB4,
        ctor: &NOTICE_TOAST,
        title_at: None,
        line_at: Some(0x60),
    },
    // The toast at the top right (`toast_feedcat_general`): a title of one line, a text of two.
    Kind {
        name: "card",
        ty: 12,
        size: 0xC8,
        seconds: 5.0,
        category: 0x3310_4E7C,
        ctor: &NOTICE_CARD,
        title_at: Some(0x98),
        line_at: Some(0xA8),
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

/// How long a notice is asked to stay: `seconds` when given and sensible, else its own; at most
/// [`MOST_SECONDS`].
pub fn stays(shown: &Shown, seconds: Option<f32>) -> f32 {
    seconds
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or_else(|| shown.seconds())
        .min(MOST_SECONDS)
}

/// What the notices have room for at the text size this player set; the normal size's when the
/// setting cannot be read.
///
/// # Safety
/// As [`parts`].
unsafe fn rooms(image: &Image) -> &'static Rooms {
    let mut size = Rooms::NORMAL_SIZE;
    if code::holds(image, &TEXT_SIZE) {
        let read = image.at(TEXT_SIZE.rva) as usize;
        let mut body = || {
            // SAFETY: the function was checked against its bytes; it takes nothing and only reads.
            size = unsafe {
                let read: unsafe extern "C" fn() -> u32 = std::mem::transmute(read);
                read()
            };
        };
        // SAFETY: the caller's promise. A read that faulted left the normal size.
        unsafe { super::under_native_lock(image, "reading the text size", &mut body) };
    }
    Rooms::at(size)
}

/// What shows `title` and `line` whole, as `kind` or as the kind that has room: one notice, or a
/// long text's parts, to be posted one after the other ([`post`]). None when there is nothing to
/// show, or this game posts no notices.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn parts(image: &Image, kind: &'static Kind, title: &str, line: &str) -> Vec<Shown> {
    if !supported(image) {
        return Vec::new();
    }
    // SAFETY: the caller's promise.
    let rooms = unsafe { rooms(image) };
    notice_fit::shown(kind, title, line, rooms)
        .map(|shown| notice_fit::parts(&shown, rooms))
        .unwrap_or_default()
}

/// What shows the words of a help box the game refused, as it does while the player turned its help
/// off; none for another kind.
///
/// # Safety
/// As [`parts`].
pub unsafe fn instead(image: &Image, refused: &Shown) -> Vec<Shown> {
    if refused.kind.name != "tip" {
        return Vec::new();
    }
    // SAFETY: the caller's promise.
    notice_fit::without_tips(refused, unsafe { rooms(image) })
}

/// `text` as a record's field takes it.
fn written(text: &str) -> CString {
    let cut = super::words(text, MOST_TEXT);
    let escaped = notice_fit::escaped(&cut.to_string_lossy());
    CString::new(escaped).unwrap_or_default()
}

/// Post a notice for `seconds` ([`stays`]): its type and id, or none when the game has no manager
/// or refused it.
///
/// # Safety
/// As [`parts`].
pub unsafe fn post(image: &Image, shown: &Shown, seconds: f32) -> Option<(u32, u32)> {
    if !supported(image) {
        return None;
    }
    let kind = shown.kind;
    let fields = [(kind.title_at, &shown.title), (kind.line_at, &shown.line)];
    let fields = fields.map(|(at, words)| (at, written(words)));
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
            put(CATEGORY, shown.category);
            put(BUTTONS, 0);
            put(SOUND_A, 0);
            put(SOUND_B, 0);
            put(TYPE, kind.ty);
            ((record + SECONDS) as *mut f32).write_unaligned(seconds);
            for (at, words) in &fields {
                if let Some(at) = at
                    && !words.is_empty()
                {
                    set_string(record + at, words.as_ptr());
                }
            }
            // The queue owns the record from here, and frees it if refused.
            id = post(m, kind.ty, record);
        }
    };
    // SAFETY: the caller's promise; the body calls only the checked functions.
    let ran = unsafe { super::under_native_lock(image, "posting a notice", &mut body) };
    (ran && id != 0).then_some((kind.ty, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_words_inside_its_record() {
        for kind in &KINDS {
            // A string field is 8 bytes (the setter fills it).
            for at in [kind.title_at, kind.line_at].into_iter().flatten() {
                assert!(at + 8 <= kind.size as usize, "{}", kind.name);
            }
            assert!(kind.title_at.or(kind.line_at).is_some(), "{}", kind.name);
            assert!(SECONDS + 4 <= kind.size as usize);
        }
        assert_eq!(kind("toast").unwrap().ty, 11);
        assert!(kind("popup").is_none());
    }

    #[test]
    fn a_notice_stays_its_own_time_or_what_was_asked_up_to_thirty_seconds() {
        let tip = notice_fit::shown(kind("tip").unwrap(), "", "Hi", Rooms::at(1)).unwrap();
        assert_eq!(stays(&tip, None), 7.5);
        assert_eq!(stays(&tip, Some(2.0)), 2.0);
        assert_eq!(stays(&tip, Some(90.0)), MOST_SECONDS);
        assert_eq!(stays(&tip, Some(f32::NAN)), 7.5);
        assert_eq!(stays(&tip, Some(-1.0)), 7.5);
        let words = "word ".repeat(200);
        let long = notice_fit::shown(kind("tip").unwrap(), "", &words, Rooms::at(1)).unwrap();
        assert_eq!(stays(&long, None), MOST_SECONDS);
    }

    #[test]
    fn no_text_brings_marks_of_its_own() {
        assert_eq!(
            written("<b>Bob & <").to_str(),
            Ok("&lt;b&gt;Bob &amp; &lt;")
        );
        let label = super::super::plain_words("Buy <b>bread", MOST_TEXT);
        assert_eq!(label.to_str(), Ok("Buy \u{2039}b\u{203A}bread"));
    }

    #[test]
    fn words_lose_control_characters_and_stop_at_a_character() {
        assert_eq!(
            super::super::words("GO\0!\n", MOST_TEXT).to_str().unwrap(),
            "GO!"
        );
        let long = "é".repeat(MOST_TEXT);
        let cut = super::super::words(&long, MOST_TEXT);
        assert!(cut.as_bytes().len() <= MOST_TEXT);
        assert!(cut.to_str().is_ok());
        // What HTML's signs take is not cut from the text.
        let signs = written(&"<".repeat(MOST_TEXT));
        assert_eq!(signs.as_bytes().len(), MOST_TEXT * "&lt;".len());
    }
}
