// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The phone's logic that needs no game: what a record of the channel is, the picture keys and
//! PNGs, and the functions' patterns. Ported in part from FasterMP's tests of `game_phone.rs`
//! and `game_picture.rs`.

use super::code::{self, Detour};
use super::events::{ACTION, BACK, EXIT, FOCUS, LAUNCH, Raw, Rules, Seen, classify};
use super::home::HOME_CLASS;
use super::story::{self, Instead, NEUTRAL_WALLPAPERS, Owner};
use super::{GALLERY, SETTINGS, decode_png, key_for};
use crate::ui::code as patterns;

const NONE: fn(u32) -> bool = |_| false;
const TILES: fn(u32) -> bool = |app| code::STOCK_APPS.contains(&app);
const WEATHER: u32 = 0x5E18_DE2B;
const SCOOTERS: u32 = 0xBB08_193C;
/// A row's hash inside an app: any.
const ROW_HASH: u32 = 0x1234;

fn rules<'a>(taken: &'a dyn Fn(u32) -> bool, captured: &'a dyn Fn(u32) -> bool) -> Rules<'a> {
    Rules {
        taken,
        tile: &TILES,
        captured,
        list: &NONE,
    }
}

fn open_settings() -> Seen {
    Seen {
        focused: SETTINGS,
        in_app: true,
        open: SETTINGS,
        list: false,
    }
}

#[test]
fn the_stock_apps_are_fourteen_distinct_tiles_with_settings_and_the_gallery() {
    let mut ids = code::STOCK_APPS.to_vec();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), code::STOCK_APPS.len());
    assert!(code::STOCK_APPS.contains(&SETTINGS) && code::STOCK_APPS.contains(&GALLERY));
    // A launch of an app that was not named before is a launch of it.
    let none = rules(&NONE, &NONE);
    let (_, _, _, seen) = classify(Seen::default(), [FOCUS, 1, SCOOTERS], &none);
    let (raw, app, _, _) = classify(seen, [ACTION, 0, LAUNCH], &none);
    assert_eq!((raw, app), (Raw::Launch, SCOOTERS));
}

#[test]
fn a_focus_then_a_launch_opens_the_focused_app() {
    let none = rules(&NONE, &NONE);
    let (raw, app, clear, seen) = classify(Seen::default(), [FOCUS, 3, SETTINGS], &none);
    assert_eq!((raw, app, clear), (Raw::Focus, SETTINGS, false));
    let (raw, app, clear, seen) = classify(seen, [ACTION, 0, LAUNCH], &none);
    assert_eq!((raw, app, clear), (Raw::Launch, SETTINGS, false));
    assert_eq!(seen, open_settings());
    // An accept inside the app is a choice in it, not a launch.
    let all = |_: u32| true;
    let (raw, app, clear, _) = classify(seen, [ACTION, 0, LAUNCH], &rules(&all, &NONE));
    assert_eq!((raw, app, clear), (Raw::Select, SETTINGS, false));
}

#[test]
fn a_taken_app_is_cleared_and_the_phone_stays_on_the_home_screen() {
    let seen = Seen {
        focused: SETTINGS,
        ..Seen::default()
    };
    let settings = |app: u32| app == SETTINGS;
    let (raw, app, clear, seen) = classify(seen, [ACTION, 0, LAUNCH], &rules(&settings, &NONE));
    assert_eq!((raw, app, clear), (Raw::Taken, SETTINGS, true));
    assert!(!seen.in_app);
    assert_eq!(seen.open, 0);
}

#[test]
fn rows_inside_an_app_and_the_way_back_to_the_home_screen() {
    let none = rules(&NONE, &NONE);
    let (raw, app, _, seen) = classify(open_settings(), [FOCUS, 1, 0], &none);
    assert_eq!((raw, app), (Raw::Row, SETTINGS));
    let (raw, _, _, seen) = classify(seen, [FOCUS, 3, 3], &none);
    assert_eq!(raw, Raw::Row);
    assert_eq!(seen.focused, SETTINGS);
    // Back on the grid: a focus on a tile.
    let (raw, _, _, seen) = classify(seen, [FOCUS, 0, WEATHER], &none);
    assert_eq!(raw, Raw::Focus);
    assert!(!seen.in_app);
    assert_eq!(seen.open, 0);
    let (raw, _, _, seen) = classify(seen, [ACTION, 0, EXIT], &none);
    assert_eq!((raw, seen), (Raw::Exit, Seen::default()));
}

#[test]
fn row_one_of_an_app_with_a_list_opens_its_page_and_back_leaves_it() {
    let settings = |app: u32| app == SETTINGS;
    let rules = Rules {
        taken: &NONE,
        tile: &TILES,
        captured: &settings,
        list: &settings,
    };
    let seen = open_settings();
    // Row 0 is captured; row 1 reaches the game and opens the page.
    let (raw, _, clear, zero) = classify(seen, [ACTION, 0, ROW_HASH], &rules);
    assert_eq!((raw, clear, zero.list), (Raw::Select, true, false));
    let (raw, _, clear, seen) = classify(seen, [ACTION, 1, ROW_HASH], &rules);
    assert_eq!((raw, clear, seen.list), (Raw::Select, false, true));
    // On the page every choice is captured, row 1 too.
    let (raw, _, _, seen) = classify(seen, [FOCUS, 0, 0], &rules);
    assert_eq!((raw, seen.list), (Raw::Row, true));
    let (raw, _, clear, seen) = classify(seen, [ACTION, 1, ROW_HASH], &rules);
    assert_eq!((raw, clear, seen.list), (Raw::Select, true, true));
    // Back leaves the page; the app stays open.
    let (raw, _, clear, seen) = classify(seen, [ACTION, 1, BACK], &rules);
    assert_eq!(
        (raw, clear, seen.list, seen.open),
        (Raw::Back, false, false, SETTINGS)
    );
}

#[test]
fn choices_are_cleared_only_in_captured_apps_and_back_always_reaches_the_game() {
    let seen = open_settings();
    let (raw, app, clear, _) = classify(seen, [ACTION, 1, ROW_HASH], &rules(&NONE, &NONE));
    assert_eq!((raw, app, clear), (Raw::Select, SETTINGS, false));
    let settings = |app: u32| app == SETTINGS;
    let captured = rules(&NONE, &settings);
    let (raw, _, clear, _) = classify(seen, [ACTION, 1, ROW_HASH], &captured);
    assert_eq!((raw, clear), (Raw::Select, true));
    let (raw, _, clear, _) = classify(seen, [ACTION, 0, BACK], &captured);
    assert_eq!((raw, clear), (Raw::Back, false));
    let (raw, _, clear, _) = classify(seen, [ACTION, 0, EXIT], &captured);
    assert_eq!((raw, clear), (Raw::Exit, false));
}

#[test]
fn there_is_no_launch_without_a_focused_tile() {
    let all = |_: u32| true;
    let (raw, _, clear, _) = classify(Seen::default(), [ACTION, 0, LAUNCH], &rules(&all, &all));
    assert_eq!((raw, clear), (Raw::Other, false));
}

#[test]
fn picture_keys_are_murmur3_of_the_name_lowered() {
    assert_eq!(key_for("Romevi_Taxi\\Icon"), key_for("romevi_taxi/icon"));
    assert_ne!(key_for("a"), key_for("b"));
    // A name over 16 bytes runs the block loop.
    assert_ne!(
        key_for("romevi_phone_taxi.icon"),
        key_for("romevi_phone_taxi.icoN2")
    );
    // MurmurHash3 x64-128 of "" with seed 0 is 0 (both halves).
    assert_eq!(key_for(""), 0);
}

fn png_of(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
    }
    out
}

#[test]
fn a_png_decodes_to_rgba_and_a_large_one_is_refused() {
    let red = png_of(1, 1, png::ColorType::Rgba, &[255, 0, 0, 128]);
    assert_eq!(decode_png(&red).unwrap(), (1, 1, vec![255, 0, 0, 128]));
    let grey = png_of(1, 1, png::ColorType::Grayscale, &[7]);
    assert_eq!(decode_png(&grey).unwrap(), (1, 1, vec![7, 7, 7, 255]));
    assert!(decode_png(b"nope").is_err());
    let side = super::MOST_SIDE + 1;
    let wide = png_of(side, 1, png::ColorType::Grayscale, &vec![0; side as usize]);
    assert!(decode_png(&wide).is_err());
}

#[test]
fn an_app_of_ours_never_has_a_stock_app_s_id() {
    for key in 1..2_000 {
        let id = super::home::app_id(key);
        assert!(id != 0 && !code::STOCK_APPS.contains(&id), "{key}");
    }
    assert_eq!(super::home::app_id(7), super::home::app_id(7));
}

#[test]
fn every_detour_moves_whole_bytes_of_its_pattern() {
    let detours: [&Detour; 10] = [
        &code::REGISTER,
        &code::UNREGISTER,
        &code::FIELD,
        &code::CLEARED,
        &code::TEXT,
        &code::NOTIFY_APPENDED,
        &code::FIND,
        &code::ASSET,
        &code::READY_TEST,
        &code::SIZE,
    ];
    for detour in detours {
        let moved = detour.moved_bytes();
        assert_eq!(moved.len(), detour.moved, "{}", detour.code.name);
        assert!(moved.len() >= 5, "{}", detour.code.name);
    }
}

#[test]
fn every_function_has_a_working_pattern_inside_the_image() {
    for code in code::ALL {
        assert!(!patterns::runs(code.bytes).is_empty(), "{}", code.name);
        assert!(
            code.rva + patterns::length(code.bytes) as u64 <= crate::image::MIN_IMAGE_SIZE,
            "{}",
            code.name
        );
    }
    for (i, a) in code::ALL.iter().enumerate() {
        for b in &code::ALL[i + 1..] {
            assert!(
                a.rva != b.rva || a.name == b.name,
                "{} and {}",
                a.name,
                b.name
            );
        }
    }
    // The peek's call goes to the peek.
    let call = patterns::runs(code::PEEK_CALL.bytes)[0].1.clone();
    let rel = i32::from_le_bytes(call[1..].try_into().unwrap());
    let end = code::PEEK_CALL.rva + call.len() as u64;
    assert_eq!(end.wrapping_add_signed(i64::from(rel)), code::PEEK.rva);
}

/// Every function, checked against the image file of the supported build itself. The file is
/// not in the repository: set `ROMEVI_GAME_IMAGE` to its path to run this check (it is skipped
/// without it, as in CI).
#[test]
fn every_function_starts_with_its_bytes_in_the_image_file() {
    let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
        eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
        return;
    };
    let file = std::fs::read(&path).expect("the image file named by ROMEVI_GAME_IMAGE");
    for code in code::ALL {
        let held = patterns::matches(code, |rva, out| {
            match patterns::file_bytes(&file, rva, out.len()) {
                Some(bytes) => {
                    out.copy_from_slice(bytes);
                    true
                }
                None => false,
            }
        });
        assert!(held, "{} (+{:#X}) does not match", code.name, code.rva);
    }
}

/// A wallpaper that is not one of the neutral ones.
const PERSONAL_WALLPAPER: u64 = 0x1234_5678_9ABC_DEF0;

#[test]
fn without_the_story_only_the_players_own_album_stays() {
    // The labels of the free roam's two album cards, as the game was seen to give them.
    const PERSONAL: u32 = 0x8EF7_B0FA;
    assert!(story::album_stays(story::OWN_PHOTOS));
    assert!(!story::album_stays(PERSONAL));
}

#[test]
fn only_neutral_wallpapers_are_offered_and_each_at_its_own_place() {
    let mut keys = NEUTRAL_WALLPAPERS.to_vec();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), NEUTRAL_WALLPAPERS.len());
    for (place, key) in (0..).zip(NEUTRAL_WALLPAPERS) {
        assert!(story::wallpaper_stays(key, place, place));
    }
    assert!(!story::wallpaper_stays(PERSONAL_WALLPAPER, 2, 2));
    // After one was taken out the places no longer agree: the script would keep another picture
    // than the one the player chose.
    assert!(!story::wallpaper_stays(NEUTRAL_WALLPAPERS[3], 3, 2));
}

#[test]
fn a_home_screen_with_a_personal_wallpaper_shows_a_neutral_one() {
    const WALLPAPER: usize = 0x50;
    let shown = story::instead(HOME_CLASS, WALLPAPER, PERSONAL_WALLPAPER, Owner::default());
    assert_eq!(shown, Some(Instead::Picture(NEUTRAL_WALLPAPERS[0])));
    assert_eq!(
        story::instead(
            HOME_CLASS,
            WALLPAPER,
            NEUTRAL_WALLPAPERS[7],
            Owner::default()
        ),
        None
    );
    // Not filled yet.
    assert_eq!(
        story::instead(HOME_CLASS, WALLPAPER, 0, Owner::default()),
        None
    );
}

#[test]
fn settings_and_fitness_name_nobody_or_the_player() {
    const SETTINGS_OBJECT: u32 = 0x4503_D726;
    const FITNESS_OBJECT: u32 = 0x6037_7C13;
    for (class, name, face) in [(SETTINGS_OBJECT, 0x38, 0x30), (FITNESS_OBJECT, 0x2C, 0x38)] {
        assert!(matches!(
            story::instead(class, name, 1, Owner::default()),
            Some(Instead::Label(_))
        ));
        assert!(matches!(
            story::instead(class, face, 1, Owner::default()),
            Some(Instead::Picture(_))
        ));
        assert_eq!(story::instead(class, 0x28, 1, Owner::default()), None);
        let owner = Owner {
            name: Some(7),
            picture: Some(9),
        };
        assert_eq!(
            story::instead(class, name, 1, owner),
            Some(Instead::Label(7))
        );
        assert_eq!(
            story::instead(class, face, 1, owner),
            Some(Instead::Picture(9))
        );
    }
}
