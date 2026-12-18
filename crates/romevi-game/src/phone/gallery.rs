// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Gallery of the resource's own, in the Gallery screen a tile borrows.
//!
//! The Gallery's script fills two lists of its data object ([`GALLERY_CLASS`]): the albums (one
//! card each, its picture key at [`GALLERY_KEY`] and its title's label at [`ALBUM_LABEL`]) and the
//! photos of the album chosen (the picture key at [`GALLERY_KEY`]; the photo grid and the
//! full-screen viewer both show it). Each append ends in the UI's appended notify, which is
//! detoured and sees it first: while an app of ours borrows the Gallery, the new element gets our
//! picture and title before the UI reads it, and an element past ours is taken out again (count
//! and change counter set back, no notify): the UI never shows it. The script is told the stock
//! album with the most photos was chosen ([`STOCK_ALBUM`]), so an album of ours has as many slots
//! as that one; which of ours was chosen is kept here.
//!
//! Ported from FasterMP's `mods/sixm/src/game_home.rs` (pull request #325, by RoxiiCz).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use super::events::{self, Raw};
use super::home::{
    self, ARRAY_ELEMENTS, ELEMENT, LIST_CHANGES, LIST_COUNT, LIST_STORAGE, OBJECT_FIELDS,
    WRAPPER_ITEM,
};
use super::{MOST_ALBUMS, MOST_PHOTOS, Screen, class_of, code, put32, put64, text, word, word32};
use crate::image::{Image, LOWEST_ADDRESS};

/// The Gallery's data object and its two lists' fields: the albums, the photos.
const GALLERY_CLASS: u32 = 0xC3DE_74CA;
const ALBUMS: usize = 0x38;
const PHOTOS: usize = 0x40;
/// Item classes of an album card and a photo.
const ALBUM_CLASS: u32 = 0x4424_72E1;
const PHOTO_CLASS: u32 = 0x8A64_9AA8;
/// Fields of both (from the item's fields): the picture key, and (albums) the title's label.
const GALLERY_KEY: usize = 0x18;
const ALBUM_LABEL: usize = 0x20;
/// The stock album the script fills when one of ours is chosen: free roam's second, the one with
/// the most photos.
const STOCK_ALBUM: u32 = 1;
/// The most elements a Gallery list is believed to have.
const MOST_ELEMENTS: u32 = 256;
/// Where in a Gallery of ours the phone is: the albums, an album's photos, one photo.
const AT_ALBUMS: u32 = 0;
const AT_PHOTOS: u32 = 1;
const AT_PHOTO: u32 = 2;

struct Album {
    label: u32,
    cover: u64,
    photos: Vec<u64>,
}

struct Gallery {
    app: u32,
    albums: Vec<Album>,
}

static GALLERIES: Mutex<Vec<Gallery>> = Mutex::new(Vec::new());
static LEVEL: AtomicU32 = AtomicU32::new(AT_ALBUMS);
/// The album of ours chosen last.
static ALBUM: AtomicU32 = AtomicU32::new(0);
static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);

fn galleries() -> std::sync::MutexGuard<'static, Vec<Gallery>> {
    GALLERIES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_gallery(app: u32) -> bool {
    app != 0 && galleries().iter().any(|gallery| gallery.app == app)
}

/// Our app `id`'s Gallery shows these albums only (none when it borrows no Gallery).
pub(super) fn set(id: u32, screen: &Screen) -> Result<(), String> {
    let Screen::Gallery { albums, .. } = screen else {
        galleries().retain(|gallery| gallery.app != id);
        return Ok(());
    };
    if albums.len() > MOST_ALBUMS || albums.iter().any(|a| a.photos.len() > MOST_PHOTOS) {
        return Err("too many albums or photos".into());
    }
    let mut made = Vec::new();
    for (i, album) in albums.iter().enumerate() {
        let label = text::label(&format!("romevi phone {id:08x} album {i}"))?;
        text::set(label, &album.title)?;
        let cover = if album.cover != 0 {
            album.cover
        } else {
            album.photos.first().copied().unwrap_or(0)
        };
        made.push(Album {
            label,
            cover,
            photos: album.photos.clone(),
        });
    }
    let mut all = galleries();
    all.retain(|gallery| gallery.app != id);
    all.push(Gallery {
        app: id,
        albums: made,
    });
    Ok(())
}

/// Only the apps `ids` have Galleries now.
pub(super) fn keep(ids: &[u32]) {
    galleries().retain(|gallery| ids.contains(&gallery.app));
}

/// A record in a Gallery of ours (from the peek, UI lock held): the index the script is to read
/// instead, if it changes, and the album of a photo chosen.
pub(super) fn event(raw: Raw, before: u32, after: u32, index: u32) -> (Option<u32>, Option<u32>) {
    match raw {
        Raw::Launch if is_gallery(after) => {
            LEVEL.store(AT_ALBUMS, Ordering::Release);
            (None, None)
        }
        Raw::Select if is_gallery(before) => {
            if LEVEL.load(Ordering::Acquire) == AT_ALBUMS {
                ALBUM.store(index, Ordering::Release);
                LEVEL.store(AT_PHOTOS, Ordering::Release);
                (Some(STOCK_ALBUM), None)
            } else {
                LEVEL.store(AT_PHOTO, Ordering::Release);
                (None, Some(ALBUM.load(Ordering::Acquire)))
            }
        }
        Raw::Back if is_gallery(before) => {
            let level = LEVEL.load(Ordering::Acquire);
            LEVEL.store(level.saturating_sub(1), Ordering::Release);
            (None, None)
        }
        _ => (None, None),
    }
}

/// Before the UI hears of an append: whether it is to (false: the element was taken out again).
fn appended(field: usize) -> bool {
    let app = events::open_app();
    if app == 0 {
        return true;
    }
    let all = galleries();
    let Some(gallery) = all.iter().find(|gallery| gallery.app == app) else {
        return true;
    };
    let Some(list_field) = [ALBUMS, PHOTOS]
        .into_iter()
        .find(|&offset| field.checked_sub(offset).and_then(class_of) == Some(GALLERY_CLASS))
    else {
        return true;
    };
    let Some(list) = word(field).filter(|&list| list as u64 >= LOWEST_ADDRESS) else {
        return true;
    };
    let (Some(count), Some(changes)) = (word32(list + LIST_COUNT), word32(list + LIST_CHANGES))
    else {
        return true;
    };
    if count == 0 || count > MOST_ELEMENTS {
        return true;
    }
    let Some(storage) = word(list + LIST_STORAGE).filter(|&s| s as u64 >= LOWEST_ADDRESS) else {
        return true;
    };
    let at = count - 1;
    let Some(item) = word(storage + ARRAY_ELEMENTS + at as usize * ELEMENT)
        .filter(|&wrapper| wrapper as u64 >= LOWEST_ADDRESS)
        .and_then(|wrapper| word(wrapper + WRAPPER_ITEM))
        .filter(|&item| item as u64 >= LOWEST_ADDRESS)
    else {
        return true;
    };
    let fields = item + OBJECT_FIELDS;
    let ours = if list_field == ALBUMS {
        if class_of(item) != Some(ALBUM_CLASS) {
            return true;
        }
        gallery.albums.get(at as usize).map(|album| {
            put64(fields + GALLERY_KEY, album.cover as usize);
            put32(fields + ALBUM_LABEL, album.label);
        })
    } else {
        if class_of(item) != Some(PHOTO_CLASS) {
            return true;
        }
        let album = ALBUM.load(Ordering::Acquire) as usize;
        gallery
            .albums
            .get(album)
            .and_then(|album| album.photos.get(at as usize))
            .map(|&key| put64(fields + GALLERY_KEY, key as usize))
    };
    if ours.is_some() {
        return true;
    }
    // Past ours: out again, as if never appended (it stays in the array, alive, until the
    // script's next append takes its place).
    put32(list + LIST_COUNT, at);
    put32(list + LIST_CHANGES, changes.wrapping_sub(1));
    false
}

/// The UI's appended notify: a Gallery of ours sees each append first.
extern "system" fn on_appended(field: usize) {
    if !std::panic::catch_unwind(|| appended(field)).unwrap_or(true) {
        return;
    }
    // SAFETY: set before the entry was changed; the title's notify.
    let go: extern "system" fn(usize) =
        unsafe { std::mem::transmute(TRAMPOLINE.load(Ordering::Acquire)) };
    go(field);
}

/// The appended notify detoured. At attach only.
pub(super) fn install(image: &Image) -> Result<(), String> {
    home::detour(
        image,
        &code::NOTIFY_APPENDED,
        on_appended as *const () as usize,
        &TRAMPOLINE,
    )
}
