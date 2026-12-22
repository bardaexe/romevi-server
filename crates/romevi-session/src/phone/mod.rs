// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own phone for server resources (`Phone`, `PhoneApp`): what the server sends a game
//! to put in its player's phone, and what the game reports back.
//!
//! The server decides; the game shows and reports. The order `phone` ([`Setup`]) is the whole of
//! what one player's phone shows besides the game's own: the resources' apps (a tile with a name
//! and an icon, and the stock screen each one borrows, filled with the resource's words and
//! pictures), and the stock apps that are hidden or taken. It is sent again whole when anything in
//! it changes; the game compares and changes only what differs. A picture comes once a session in
//! the order `phonePicture` ([`Picture`]), before the first setup that names it.
//!
//! The game reports what its phone can do once a session (`phone.support`, [`Support`]), how the
//! phone is held when that changes (`phone.state`, the game's own state number) and what the
//! player did in it (`phone.event`, [`Event`]). A report names an app by what the server sent
//! ([`Target`]): a stock app by ROME VI's word for it ([`STOCK_APPS`]), an app of a resource by
//! the id the server gave it. The game's hashes for the stock apps stay in the game.

mod reports;
mod setup;
#[cfg(test)]
mod tests;

pub use reports::{Event, Kind, Support, Target};
pub use setup::{Album, App, Icon, Picture, Rows, Screen, Setup};

/// The stock apps of the phone's home screen in free roam, by ROME VI's word for each, in the
/// order of the home screen: messages (WhatUp), vehicles (Scooter Bros), taxi (RydeMe),
/// contacts, camera, payments (BuckMe), fitness, gallery, photos (Snapmatic), news, weather,
/// realestate (Vice City Real Estate), video (WAiNK) and settings. Most are the game's own app
/// ids; `vehicles`, `realestate` and `video` are ROME VI's words for ids whose spelling is unknown.
pub const STOCK_APPS: [&str; 14] = [
    "messages",
    "vehicles",
    "taxi",
    "contacts",
    "camera",
    "payments",
    "fitness",
    "gallery",
    "photos",
    "news",
    "weather",
    "realestate",
    "video",
    "settings",
];

/// The stock app that is never shown as the game has it: it ends the game when it opens in free
/// roam (needs checking in game why). A game hides it unless its setup hides or takes it.
pub const CONTACTS: &str = "contacts";
/// The stock screens an app of a resource can borrow.
pub const SETTINGS: &str = "settings";
pub const GALLERY: &str = "gallery";

/// The most apps of resources one phone shows (the game's home screen has room for these).
pub const MAX_APPS: usize = 12;
/// Bytes of an app's name on the home screen.
pub const MAX_LABEL: usize = 32;
/// Bytes of a text on a borrowed screen: a title, a row, an album's title.
pub const MAX_TEXT: usize = 120;
/// The rows of a borrowed Settings screen: its two rows, and the extra row of its section.
pub const MIN_ROWS: usize = 2;
pub const MAX_ROWS: usize = 3;
/// The rows of the list page the second row of a Settings screen opens.
pub const MAX_LIST: usize = 11;
/// The albums of a borrowed Gallery, and the photos of one album (the slots of the game's
/// largest album).
pub const MAX_ALBUMS: usize = 3;
pub const MAX_PHOTOS: usize = 19;
/// The pictures a game holds, all resources together.
pub const MAX_PICTURES: usize = 16;
/// Bytes of a picture's name on the wire (`<resource>.<name>`).
pub const MAX_PICTURE_NAME: usize = 112;
/// The largest picture file (a PNG), and the longest side in pixels.
pub const MAX_PICTURE_BYTES: usize = 160 * 1024;
pub const MAX_PICTURE_SIDE: u32 = 512;
/// Reports a game may make in a second; the server drops the rest.
pub const REPORTS_PER_SECOND: usize = 20;

/// The phone's states the game names, by its own numbers (others come with no name).
pub const AWAY: i32 = -1;
pub const CALLING: i32 = 0;
pub const CALL: i32 = 4;
pub const CLOSING: i32 = 5;
pub const HOME: i32 = 9;
pub const CAMERA: i32 = 13;
pub const CLOSING_FROM_CAMERA: i32 = 14;

/// The word for the phone's state `state`, as the resources read it.
pub fn state_word(state: i32) -> &'static str {
    match state {
        AWAY => "away",
        HOME => "home",
        CAMERA => "camera",
        CLOSING | CLOSING_FROM_CAMERA => "closing",
        CALLING => "calling",
        CALL => "call",
        _ => "other",
    }
}

/// The phone models this build's game gives the player, by their 64-bit model keys: the game
/// picks one of them, another nearly every time it is asked, unless the server keeps one for
/// the player ([`crate::order::PhoneModels`]). In this order they look blue-grey, black with a
/// home button, all screen with a camera hole, black and silver, and long and thin. Only these
/// reach a game's phone: a key from a script that is not one of them is refused. The list and
/// the looks need checking in the game.
pub const MODELS: [u64; 5] = [
    0x27FF_07A6_69B1_98F4,
    0x63DC_BE3A_4DD2_BE9C,
    0xE9FF_829E_A802_6027,
    0xA269_0C9F_7F09_2251,
    0x3270_45F4_EAA2_AF0A,
];

/// Whether `model` is one of the phones of [`MODELS`].
pub fn is_model(model: u64) -> bool {
    MODELS.contains(&model)
}

/// Whether a stock app is named by `word`.
pub fn is_stock(word: &str) -> bool {
    STOCK_APPS.contains(&word)
}

/// Whether `name` is a picture's name on the wire: 1 to [`MAX_PICTURE_NAME`] bytes of letters,
/// digits, `_`, `-` and `.`.
pub fn is_picture_name(name: &str) -> bool {
    (1..=MAX_PICTURE_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Text the game can show: 1 to `most` bytes, no control characters.
fn text_ok(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len()) && !text.chars().any(char::is_control)
}

/// Text that may be left empty.
fn optional_ok(text: &str, most: usize) -> bool {
    text.is_empty() || text_ok(text, most)
}
