// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stock phone without the story: what of the story's two characters the phone's own apps
//! are kept from showing while the player is on a server.
//!
//! - The Gallery's albums of the story: only the album of the player's own photos stays.
//! - The wallpapers of a character: only [`NEUTRAL_WALLPAPERS`] are offered, and a home screen
//!   with any other shows the first of them.
//! - The character's name and picture at the head of Settings and of Fitness: the player's
//!   ([`set_owner`]), and until those are there the game's own words and picture for a phone
//!   without an owner.
//!
//! The scripts fill the apps as in the story and the UI is given something else to show, so
//! nothing of the game's saves, settings or photos is changed. Off ([`hide`]), every app is the
//! game's own again the next time it opens.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::appended::Appended;
use super::home::{HOME_CLASS, OBJECT_FIELDS, notify_field};
use super::{class_of, put32, put64, text, word, word32};

/// The Gallery's album of the photos the player took: the title's label of its card. The other
/// albums come from the story's picture service.
pub(super) const OWN_PHOTOS: u32 = 0x7CE9_29F1;

/// The wallpapers that belong to nobody, by picture key, in the order the Settings app lists
/// them (colours, patterns, a hilltop, a night sky; seen in the game). What the list has after
/// them, or in a character's own list, is not offered.
pub(super) const NEUTRAL_WALLPAPERS: [u64; 20] = [
    0xC58E_8A5D_4654_2B25,
    0x62F9_4164_2BF8_E671,
    0x4A6B_232E_06E9_087A,
    0x1A7F_96C5_2354_3E62,
    0xD1C4_4F9A_2EE5_13F9,
    0x57D0_C6A3_8EE1_206A,
    0xE165_444B_E32F_36AD,
    0xB7DD_2180_3A78_E96A,
    0x7B06_721C_7985_4198,
    0x87E7_EB09_5398_8ECD,
    0x9858_208A_3E39_0437,
    0x99D1_A5C5_9B06_7AE1,
    0xF511_75E5_4863_FACE,
    0xF428_23D7_CD84_BD92,
    0xB119_B9E3_7B70_6912,
    0x051A_B219_C911_B857,
    0x2754_C78C_4A0D_308D,
    0x68C2_7CEE_5AD6_DE04,
    0x98BC_EDE1_C92A_CC8B,
    0xE156_948C_D215_9928,
];
/// The item class of a wallpaper in Settings, and its fields: its place in the script's list and
/// its picture key.
pub(super) const WALLPAPER_CLASS: u32 = 0x78B9_5C98;
const WALLPAPER_PLACE: usize = 0x4;
const WALLPAPER_KEY: usize = 0x8;
/// The home screen's wallpaper key.
const HOME_WALLPAPER: usize = 0x50;

/// The game's words and picture for a phone without an owner.
const NOBODY_NAME: u32 = 0x0C71_08C0;
const NOBODY_PICTURE: u64 = 0x2B1E_7A73_8B07_F219;
/// Where an app's data object holds its owner: the class, the name's label and the picture key.
const OWNERS: [(u32, usize, usize); 2] = [
    // Settings.
    (0x4503_D726, 0x38, 0x30),
    // Fitness.
    (0x6037_7C13, 0x2C, 0x38),
];

static HIDDEN: AtomicBool = AtomicBool::new(false);
/// The label of the owner's name and the key of their picture; 0 for none.
static OWNER_NAME: AtomicU32 = AtomicU32::new(0);
static OWNER_PICTURE: AtomicU64 = AtomicU64::new(0);

/// Whose phone it is: the label of their name and the key of their picture, each when known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Owner {
    pub name: Option<u32>,
    pub picture: Option<u64>,
}

/// The picture of a phone's owner, by its key in the game's picture store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerPicture {
    /// One the server sent (`super::picture_key`).
    Sent(u64),
    /// One the game made itself, and its texture's name.
    Made(u64, u32),
}

/// The name and the picture of the phone's owner while the story is hidden; none: the game's own for
/// a phone without one. An app that is open shows them at once. On the framework's script thread.
pub fn set_owner(name: Option<&str>, picture: Option<OwnerPicture>) -> Result<(), String> {
    let (key, made) = match picture {
        Some(OwnerPicture::Sent(key)) => (key, None),
        Some(OwnerPicture::Made(key, texture)) => (key, Some((key, texture))),
        None => (0, None),
    };
    super::picture::lend(made);
    OWNER_PICTURE.store(key, Ordering::Release);
    let label = name.map(text::label).transpose();
    OWNER_NAME.store(
        label.as_ref().ok().copied().flatten().unwrap_or(0),
        Ordering::Release,
    );
    show_owner_now();
    label.map(|_| ())
}

fn owner() -> Owner {
    Owner {
        name: Some(OWNER_NAME.load(Ordering::Acquire)).filter(|name| *name != 0),
        picture: Some(OWNER_PICTURE.load(Ordering::Acquire)).filter(|key| *key != 0),
    }
}

/// Whether the phone's apps are to show nothing of the story from now: the client says so each
/// frame, true while the player is on a server.
pub fn hide(on: bool) {
    HIDDEN.store(on, Ordering::Release);
}

/// Whether the story is kept out of the phone.
pub(super) fn hidden() -> bool {
    HIDDEN.load(Ordering::Acquire)
}

/// Whether an album whose title has the label `title` stays without the story.
pub(super) fn album_stays(title: u32) -> bool {
    title == OWN_PHOTOS
}

/// Whether the wallpaper `key`, at `place` in the script's list, stays at `at` in the list the
/// player sees: a neutral one, and only at its own place, since the script is told the place the
/// player chose.
pub(super) fn wallpaper_stays(key: u64, place: u32, at: u32) -> bool {
    NEUTRAL_WALLPAPERS.contains(&key) && place == at
}

/// Whether an element appended to a list stays without the story, as far as it is a wallpaper.
pub(super) fn stays(element: &Appended) -> bool {
    if element.class != WALLPAPER_CLASS {
        return true;
    }
    match (
        word(element.fields + WALLPAPER_KEY),
        word32(element.fields + WALLPAPER_PLACE),
    ) {
        (Some(key), Some(place)) => wallpaper_stays(key as u64, place, element.at),
        _ => true,
    }
}

/// What a field of an app's data object shows instead without the story.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Instead {
    Label(u32),
    Picture(u64),
}

/// What the field `offset` of an object of `class` shows instead of a character's, if it is one
/// that names them. `picture`: the key a picture field holds now.
pub(super) fn instead(class: u32, offset: usize, picture: u64, owner: Owner) -> Option<Instead> {
    if class == HOME_CLASS {
        return (offset == HOME_WALLPAPER
            && picture != 0
            && !NEUTRAL_WALLPAPERS.contains(&picture))
        .then_some(Instead::Picture(NEUTRAL_WALLPAPERS[0]));
    }
    let (_, name, face) = OWNERS.into_iter().find(|(owner, ..)| *owner == class)?;
    match offset {
        offset if offset == name => Some(Instead::Label(owner.name.unwrap_or(NOBODY_NAME))),
        offset if offset == face => Some(Instead::Picture(owner.picture.unwrap_or(NOBODY_PICTURE))),
        _ => None,
    }
}

/// The field offsets [`instead`] may answer for.
const OFFSETS: [usize; 4] = [0x2C, 0x30, 0x38, HOME_WALLPAPER];

/// The script changed `field` and told the UI: a character's name, face or wallpaper is replaced
/// and the UI told again. On the script's thread, after the title's own notify.
pub(super) fn field_notified(field: usize) {
    if !hidden() {
        return;
    }
    let found = OFFSETS.into_iter().find_map(|offset| {
        let object = field.checked_sub(OBJECT_FIELDS + offset)?;
        instead(class_of(object)?, offset, word(field)? as u64, owner())
    });
    if let Some(instead) = found {
        put(field, instead);
    }
}

/// `field` shows `instead` from now, and the UI is told when that is something else than before.
fn put(field: usize, instead: Instead) {
    match instead {
        Instead::Label(label) if word32(field) != Some(label) => put32(field, label),
        Instead::Picture(key) if word(field) != Some(key as usize) => put64(field, key as usize),
        _ => return,
    }
    notify_field(field);
}

/// The scripts gave the UI the data object `object`: in one of [`OWNERS`], what its script wrote before
/// the UI knew it is replaced too. On the script's thread.
pub(super) fn registered(object: usize) {
    if let Some(class) = class_of(object) {
        show_owner(object, class);
    }
}

/// The apps of [`OWNERS`] the UI has now show the owner as they are now. On the framework's script thread.
fn show_owner_now() {
    let Some(image) = crate::image::Image::get() else {
        return;
    };
    for (class, ..) in OWNERS {
        let mut body = || {
            // SAFETY: under the scripts' lock, on their thread; the object is not kept.
            if let Some(object) = unsafe { crate::ui::switch_tiles::source::of_class(image, class) }
            {
                show_owner(object as usize, class);
            }
        };
        // SAFETY: the body calls only functions that were checked.
        unsafe { crate::ui::under_native_lock(image, "the phone owner's fields", &mut body) };
    }
}

/// The owner as they are now in the app whose data object is `object`, of class `class`.
fn show_owner(object: usize, class: u32) {
    if !hidden() {
        return;
    }
    let Some((_, name, face)) = OWNERS.into_iter().find(|(owner, ..)| *owner == class) else {
        return;
    };
    for offset in [name, face] {
        if let Some(instead) = instead(class, offset, 0, owner()) {
            put(object + OBJECT_FIELDS + offset, instead);
        }
    }
}
