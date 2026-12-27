// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::builtin::joaat;
use super::movie::{HEAP_SETTINGS_BYTES, Viewport, address_text, memory_params};
use super::value::{MOST_TEXT, Plain, Value, kind, text_of};
use super::*;

/// The image base of the supported build's file, for reading its class tables.
const FILE_BASE: u64 = 0x1_4000_0000;

#[test]
fn every_function_has_a_working_pattern_inside_the_image_and_its_own_place() {
    for (index, function) in ALL.iter().enumerate() {
        assert!(!code::runs(function.bytes).is_empty(), "{}", function.name);
        assert!(
            function.rva + code::length(function.bytes) as u64 <= crate::image::MIN_IMAGE_SIZE,
            "{}",
            function.name
        );
        assert!(
            ALL.iter()
                .skip(index + 1)
                .all(|other| other.rva != function.rva),
            "{} twice",
            function.name
        );
    }
    for slot in SLOTS {
        assert!(
            slot.table + slot.slot < crate::image::MIN_IMAGE_SIZE,
            "{}",
            slot.name
        );
        assert_eq!(slot.slot % 8, 0, "{}", slot.name);
    }
}

#[test]
fn the_names_hash_as_the_managers_requests_in_the_dump() {
    assert_eq!(joaat("hud"), 0x944F_A9D9);
    assert_eq!(joaat("generic_movie"), 0xAB27_4720);
    assert_eq!(joaat("MINIMAP"), 0x3D88_F3F5);
    assert_eq!(joaat("input_icons"), 0x280B_CC4A);
}

#[test]
fn the_parameters_follow_the_games_builder() {
    // The manager's heap settings as the dump held them.
    let mut settings = [0u8; HEAP_SETTINGS_BYTES];
    settings[0x02] = 0x80;
    settings[0x03] = 0x02;
    settings[0x08] = 0x04;
    settings[0x0C] = 0x07;
    settings[0x10] = 0x10;
    settings[0x18] = 0x22;
    settings[0x36] = 0x80;
    settings[0x37] = 0x3E;
    settings[0x38..0x4C].fill(0xFF);
    let params = memory_params(&settings);
    assert_eq!(params[0x00..0x04], 5u32.to_le_bytes());
    assert_eq!(params[0x04..0x08], 7u32.to_le_bytes());
    assert_eq!(params[0x08..0x10], 0x10u64.to_le_bytes());
    assert_eq!(params[0x10..0x18], 0x22u64.to_le_bytes());
    assert_eq!(params[0x18..0x20], (-1i64).to_le_bytes());
    assert_eq!(params[0x20..0x40], settings[0x28..0x48]);
    assert_eq!(params[0x40..0x48], settings[0x48..0x50]);
}

#[test]
fn a_viewport_is_the_rectangle_in_the_buffer() {
    let viewport = Viewport::of([3840, 2160], [0.8, 0.85, 0.18, 0.12]);
    assert_eq!(viewport.buffer, [3840, 2160]);
    assert_eq!((viewport.left, viewport.top), (3072, 1836));
    assert_eq!((viewport.width, viewport.height), (691, 259));
    assert_eq!((viewport.scale, viewport.aspect), (1.0, 1.0));
    let tiny = Viewport::of([3840, 2160], [2.0, -1.0, 0.0, 0.0]);
    assert_eq!(
        (tiny.left, tiny.top, tiny.width, tiny.height),
        (3840, 0, 1, 1)
    );
}

#[test]
fn the_address_text_names_the_bytes() {
    let bytes = [b'G', b'F', b'X', 10, 0, 0, 0, 0];
    let text = address_text(&bytes, "plain").unwrap();
    let text = text.to_str().unwrap();
    assert!(text.starts_with("memory:$"));
    assert!(text.ends_with(",8,0:romevi:gfx:plain"));
    let address = &text["memory:$".len()..text.find(',').unwrap()];
    assert_eq!(
        usize::from_str_radix(address, 16).unwrap(),
        bytes.as_ptr().addr()
    );
}

#[test]
fn every_plain_value_comes_back_as_it_went() {
    for plain in [
        Plain::Nil,
        Plain::Bool(true),
        Plain::Bool(false),
        Plain::Number(88.5),
        Plain::Number(-3.0),
        Plain::Text("speed".into()),
    ] {
        let text = text_of(&plain);
        let value = Value::of(&plain, text.as_deref());
        let back = value.plain(
            |_| panic!("a text of ours is no managed string"),
            |address| {
                assert_eq!(address, text.as_ref().unwrap().as_ptr() as u64);
                Some(text.as_ref().unwrap().to_str().unwrap().to_owned())
            },
        );
        assert_eq!(back, plain);
        assert_eq!(value.links, [u64::MAX; 2]);
    }
    let integer = Value {
        kind: kind::INTEGER,
        data: u64::from((-7i32) as u32),
        ..Value::empty()
    };
    assert_eq!(integer.plain(|_| 0, |_| None), Plain::Number(-7.0));
    // A managed string holds the address its C string's address is at.
    let managed = Value {
        kind: kind::STRING | value::MANAGED,
        data: 0x100,
        ..Value::empty()
    };
    assert!(managed.managed());
    let word = |address: u64| if address == 0x100 { 0x200 } else { 0 };
    let read = |address: u64| (address == 0x200).then(|| "x".to_owned());
    assert_eq!(managed.plain(word, read), Plain::Text("x".into()));
    assert_eq!(managed.plain(|_| 0, read), Plain::Nil);
}

#[test]
fn a_path_starts_from_the_movies_main_timeline() {
    for (path, full) in [
        ("speed.text", "root.speed.text"),
        ("bar.gotoAndStop", "root.bar.gotoAndStop"),
    ] {
        let text = super::movie::path_text(path).expect("no zero in it");
        assert_eq!(text.to_str(), Ok(full));
    }
    assert!(super::movie::path_text("a\0b").is_err());
}

#[test]
fn text_is_cut_at_the_limit_on_a_character() {
    let long = "é".repeat(MOST_TEXT);
    let cut = text_of(&Plain::Text(long)).unwrap();
    assert!(cut.as_bytes().len() <= MOST_TEXT);
    assert!(std::str::from_utf8(cut.as_bytes()).is_ok());
    let exact = "a".repeat(MOST_TEXT);
    assert_eq!(
        text_of(&Plain::Text(exact.clone())).unwrap().as_bytes(),
        exact.as_bytes()
    );
    assert_eq!(
        text_of(&Plain::Text("a\0b".into())).unwrap().as_bytes(),
        b"a"
    );
    assert!(text_of(&Plain::Number(1.0)).is_none());
}

/// Every function and class slot, checked against the image file of the supported build itself.
/// The file is not in the repository: set `ROMEVI_GAME_IMAGE` to its path to run this check (it
/// is skipped without it, as in CI).
#[test]
fn every_function_and_slot_holds_in_the_image_file() {
    let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
        eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
        return;
    };
    let file = std::fs::read(&path).expect("the image file named by ROMEVI_GAME_IMAGE");
    for function in ALL {
        let held = code::matches(function, |rva, out| {
            match code::file_bytes(&file, rva, out.len()) {
                Some(bytes) => {
                    out.copy_from_slice(bytes);
                    true
                }
                None => false,
            }
        });
        assert!(
            held,
            "{} (+{:#X}) does not match",
            function.name, function.rva
        );
    }
    for slot in SLOTS {
        let bytes = code::file_bytes(&file, slot.table + slot.slot, 8).expect(slot.name);
        let held = u64::from_le_bytes(bytes.try_into().unwrap()) - FILE_BASE;
        assert_eq!(held, slot.function, "{}", slot.name);
    }
}
