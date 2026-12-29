// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Changed by the ROME VI contributors, 2026: `put_picture` and `picture_store_built`, for the
// screen text's pages (`crate::ui::screen_text`).

//! The game's own phone for server resources: tiles of their own on its home screen (a name, an
//! icon, a dot), stock tiles hidden or taken, the stock screen a tile borrows (Settings with its
//! rows and list page, the Gallery with its albums) filled with the server's words and pictures,
//! and what the player does in it, read from the phone's own event channel.
//!
//! The client gives the whole of what the phone shows ([`apply`]) and pictures one at a time
//! ([`picture`]); it reads what the player did ([`take_events`]). The game's scripts do the rest:
//! this changes only what they hand to the UI, on their own thread and right after the title's own
//! code, so the phone stays the game's.
//!
//! Every function of the title used here is compared with its bytes before anything is patched
//! ([`code`]); the hooks go in while the runtime attaches the framework ([`install`]), before any
//! game thread runs. What did not check out is reported ([`Support`]) and left alone.
//!
//! Ported from FasterMP (formerly SixM; GPL-3.0-or-later): `mods/sixm/src/game_phone.rs`,
//! `game_home.rs`, `game_text.rs` and `game_picture.rs` of its pull requests #325 and #343, by
//! RoxiiCz. The ways into the title (its UI objects, the picture store, the text table) were
//! found by VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT), as FasterMP
//! carries them; the root `NOTICE.md` holds the notices.

mod appended;
mod code;
mod events;
mod gallery;
mod home;
mod picture;
mod screens;
mod story;
#[cfg(test)]
mod tests;
mod text;
mod under;

pub(crate) use code::NOTIFY_FIELD;
pub use code::{ALL, STOCK_APPS};
pub use events::{Event, Kind};
pub use picture::{decode_png, key_for};
pub use story::{OwnerPicture, hide as hide_story, set_owner};
pub use under::{Hold, app_open, hold, let_open, take_backs};

use std::sync::atomic::{AtomicBool, Ordering};

use crate::image::{Image, LOWEST_ADDRESS};

/// The stock screens a tile can borrow, by their tile's id.
pub const SETTINGS: u32 = 0xA4FE_B6F7;
pub const GALLERY: u32 = 0x1A7E_17BC;
/// The most apps of resources on the home screen, and stock apps hidden or taken.
pub const MOST_APPS: usize = 12;
pub const MOST_STOCK: usize = 16;
/// The most rows a borrowed Settings screen shows (two, and the row of its section), and its list
/// page's.
pub const MOST_ROWS: usize = 3;
pub const MOST_LIST_ROWS: usize = 11;
/// A borrowed Gallery's albums, and the photos of one.
pub const MOST_ALBUMS: usize = 3;
pub const MOST_PHOTOS: usize = 64;
/// Pictures a session makes.
pub const MOST_PICTURES: usize = 16;
/// The largest side of a picture, in pixels.
pub const MOST_SIDE: u32 = 512;

/// What this game's phone can do: what checked out at attach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Support {
    /// The events are read and the home screen and borrowed screens can change.
    pub apps: bool,
    /// Pictures can go into the game's picture store and be shown.
    pub pictures: bool,
}

/// What a borrowed screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// None: opening the tile opens nothing in the game (its launch is taken).
    #[default]
    None,
    /// The Settings screen: its head, one to [`MOST_ROWS`] rows (the third is its section's, under
    /// `section`), and the list page its second row opens (none: a row like the others).
    Settings {
        title: String,
        subtitle: String,
        rows: Vec<String>,
        section: String,
        list: Vec<String>,
    },
    /// The Gallery: its head and albums (title, cover key, photo keys; 0 for the first photo).
    Gallery { head: String, albums: Vec<Album> },
}

/// An album of a borrowed Gallery.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Album {
    pub title: String,
    pub cover: u64,
    pub photos: Vec<u64>,
}

/// An app of a resource, as the client gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// The server's id: what its events carry.
    pub key: u32,
    pub words: String,
    /// The stock app whose icon it shows (0: the home screen's last icon).
    pub icon_of: u32,
    /// Its own picture ([`key_for`]; 0: none).
    pub picture: u64,
    pub dot: bool,
    pub screen: Screen,
}

/// Everything the phone shows of the resources.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub apps: Vec<App>,
    /// Stock apps without a tile, by tile id.
    pub hidden: Vec<u32>,
    /// Stock apps whose launch opens nothing (the resources hear it), by tile id.
    pub taken: Vec<u32>,
    /// Stock tiles with the dot of something new, by tile id.
    pub badges: Vec<u32>,
    /// Stock tiles greyed out, by tile id (their launch is taken too).
    pub disabled: Vec<u32>,
}

/// Whether [`install`] patched the game.
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Check the title's functions and put the hooks in. Only while the runtime attaches the
/// framework, before any game thread runs; once.
pub fn install(image: &'static Image) -> Support {
    if INSTALLED.swap(true, Ordering::AcqRel) {
        return support();
    }
    // The list menus check the text lookup's first bytes once: they see them before it is hooked.
    let _ = crate::ui::list_menu::supported(image);
    // So does the pause menu, which hooks the lookup after the phone.
    let _ = crate::ui::pause::code::supported(image);
    let apps = code::all_hold(image, &code::APPS)
        && text::install(image).is_ok()
        && home::install(image).is_ok()
        && events::install(image).is_ok();
    if apps {
        // The Gallery's appends are followed only once the rest is.
        if let Err(error) = gallery::install(image) {
            tracing::warn!("phone: the Gallery stays the game's: {error}");
        }
    }
    let pictures =
        apps && code::all_hold(image, &code::PICTURES) && picture::install(image).is_ok();
    SUPPORT.store(pack(Support { apps, pictures }), Ordering::Release);
    tracing::info!("phone: apps {apps}, pictures {pictures}");
    support()
}

/// [`Support`] as bits, for a lock-free read.
static SUPPORT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
const APPS_BIT: u8 = 1 << 0;
const PICTURES_BIT: u8 = 1 << 1;

fn pack(support: Support) -> u8 {
    (u8::from(support.apps) * APPS_BIT) | (u8::from(support.pictures) * PICTURES_BIT)
}

/// What [`install`] found.
pub fn support() -> Support {
    let bits = SUPPORT.load(Ordering::Acquire);
    Support {
        apps: bits & APPS_BIT != 0,
        pictures: bits & PICTURES_BIT != 0,
    }
}

/// What the phone shows of the resources from now: tiles from the next time the phone fills its
/// home screen, a borrowed screen's words the next time it opens (its list page at once).
pub fn apply(setup: &Setup) -> Result<(), String> {
    if !support().apps {
        return Err("the phone is not followed in this game".into());
    }
    home::apply(setup)
}

/// The picture `name` from a PNG: its key. It goes into the game's store at a later
/// [`tick`], one picture a tick; a tile can name the key at once.
pub fn picture(name: &str, png: &[u8]) -> Result<u64, String> {
    if !support().pictures {
        return Err("pictures are not supported in this game".into());
    }
    picture::load(name, png)
}

/// The key of the picture `name` ([`picture`] gives the same).
pub fn picture_key(name: &str) -> u64 {
    picture::key_of(name)
}

/// Whether the picture `key` is in the game's store.
pub fn picture_ready(key: u64) -> bool {
    picture::ready(key)
}

/// A picture of the framework's own into the game's picture store at once, under `name`, as RGBA
/// pixels of `width` by `height` (each side at most [`MOST_SIDE`]): its key and its texture's
/// hash, as a sprite takes them. It needs none of the phone's hooks; a key there already (from
/// before a reload) is used again. On the framework's script thread, inside its scope.
pub fn put_picture(
    image: &Image,
    name: &str,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(u64, u32), String> {
    picture::put(image, name, width, height, pixels)
}

/// A PNG's pixels as [`put_picture`] takes them, with its width and height.
pub fn decode_picture(png: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    picture::decode_png(png)
}

/// Whether the game's picture store is built, so a picture put in now is not refused as too
/// early.
pub fn picture_store_built(image: &Image) -> bool {
    picture::store_built(image)
}

/// Each frame, on the framework's script thread: the next picture into the store, and words a
/// reloaded text table took away put back.
pub fn tick(image: &Image) {
    if support().pictures {
        picture::tick(image);
    }
    if support().apps {
        text::tick(image);
    }
}

/// What the player did in the phone since the last call.
pub fn take_events() -> Vec<Event> {
    events::take()
}

/// The open app of a resource (its key), if one is.
pub fn open_app() -> Option<u32> {
    home::key_of(events::open_app())
}

// ---- memory of the title's objects -----------------------------------------------------------

/// The title's base address.
fn base() -> Option<usize> {
    Image::get().map(|image| image.base as usize)
}

/// A pointer-sized word at `at`, if it can be read.
fn word(at: usize) -> Option<usize> {
    let image = Image::get()?;
    (at as u64 >= LOWEST_ADDRESS)
        .then(|| image.read_u64(at as u64))
        .flatten()
        .map(|value| value as usize)
}

fn word32(at: usize) -> Option<u32> {
    let image = Image::get()?;
    (at as u64 >= LOWEST_ADDRESS)
        .then(|| image.read_u32(at as u64))
        .flatten()
}

fn byte(at: usize) -> Option<u8> {
    let image = Image::get()?;
    (at as u64 >= LOWEST_ADDRESS)
        .then(|| image.read::<1>(at as u64))
        .flatten()
        .map(|[value]| value)
}

/// Copy `to.len()` bytes from `at`, if all can be read.
fn copy(at: usize, to: &mut [u8]) -> bool {
    at as u64 >= LOWEST_ADDRESS && Image::get().is_some_and(|image| image.read_into(at as u64, to))
}

/// Where the class hash of a VM object's class sits.
const CLASS_HASH: usize = 0x18;

/// The class hash of a VM object (its class at +0, the hash at class + [`CLASS_HASH`]).
fn class_of(object: usize) -> Option<u32> {
    word(object)
        .filter(|&class| class != 0)
        .and_then(|class| word32(class + CLASS_HASH))
}

fn put32(at: usize, value: u32) {
    // SAFETY: a field of a VM object read just before, on the script's thread.
    unsafe { (at as *mut u32).write_unaligned(value) }
}

fn put64(at: usize, value: usize) {
    // SAFETY: as above.
    unsafe { (at as *mut usize).write_unaligned(value) }
}

fn put8(at: usize, value: u8) {
    // SAFETY: as above.
    unsafe { (at as *mut u8).write(value) }
}

/// `work(base)` with the scripts' UI lock (the script native lock) held, taken and given back
/// with the title's own functions. The lock is re-entrant: the hooks run with it held already.
fn ui_locked<R>(work: impl FnOnce(usize) -> R) -> Option<R> {
    let base = base()?;
    // SAFETY: the title's lock functions (checked by `code::APPS`), on its native lock.
    let (lock, unlock): (extern "system" fn(usize), extern "system" fn(usize)) = unsafe {
        (
            std::mem::transmute::<usize, extern "system" fn(usize)>(
                base + crate::lock::ACQUIRE as usize,
            ),
            std::mem::transmute::<usize, extern "system" fn(usize)>(
                base + crate::lock::RELEASE as usize,
            ),
        )
    };
    let lock_object = base + crate::lock::SCRIPT_LOCK as usize;
    lock(lock_object);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(base)));
    unlock(lock_object);
    result.ok()
}
