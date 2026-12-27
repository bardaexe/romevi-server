// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// The stage's rectangle 0..640 x 0..360 pixels in twips, bit-packed with 15-bit fields.
const STAGE: [u8; 9] = [0x78, 0x00, 0x06, 0x40, 0x00, 0x00, 0x0E, 0x10, 0x00];
/// `FileAttributes` with the ActionScript 3 flag, and without.
const AS3: u8 = 0x08;
const AS2: u8 = 0x00;

/// A tag with a short or a long header.
fn tag(code: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    if body.len() < 0x3F {
        out.extend(((code << 6) | body.len() as u16).to_le_bytes());
    } else {
        out.extend(((code << 6) | 0x3F).to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
    }
    out.extend(body);
    out
}

/// A movie of `tags` after `FileAttributes` with `flags`, ended, with a right header.
fn movie_with(signature: &[u8; 3], flags: u8, tags: &[Vec<u8>]) -> Vec<u8> {
    let mut body = STAGE.to_vec();
    body.extend((30u16 << 8).to_le_bytes());
    body.extend(1u16.to_le_bytes());
    body.extend(tag(69, &[flags, 0, 0, 0]));
    for each in tags {
        body.extend(each);
    }
    body.extend(tag(0, &[]));
    let mut out = signature.to_vec();
    out.push(10);
    out.extend(((body.len() + 8) as u32).to_le_bytes());
    out.extend(body);
    out
}

fn movie(tags: &[Vec<u8>]) -> Vec<u8> {
    movie_with(b"GFX", AS3, tags)
}

/// A shape-like tag the check lets through (`DefineShape3`, an id and some bytes).
fn shape() -> Vec<u8> {
    tag(32, &[1, 0, 0, 0, 0, 0])
}

/// An import of one name from `from`.
fn import(code: u16, from: &str) -> Vec<u8> {
    let mut body = from.as_bytes().to_vec();
    body.push(0);
    if code == 71 {
        body.extend([1, 0]);
    }
    body.extend(1u16.to_le_bytes());
    body.extend(2u16.to_le_bytes());
    body.extend(b"Main_font\0");
    tag(code, &body)
}

/// A sprite holding `tags`, ended.
fn sprite(tags: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![5, 0, 1, 0];
    for each in tags {
        body.extend(each);
    }
    body.extend(tag(0, &[]));
    tag(39, &body)
}

/// A `DefineButton` with one record (an empty matrix) and an action list.
fn button(actions: &[u8]) -> Vec<u8> {
    let mut body = vec![3, 0];
    body.extend([0x08, 1, 0, 1, 0, 0x00]);
    body.push(0);
    body.extend(actions);
    body.push(0);
    tag(7, &body)
}

#[test]
fn a_clean_movie_passes_and_says_what_it_is() {
    let bytes = movie(&[shape(), sprite(&[shape()]), import(71, "gfxfontlib.swf")]);
    let facts = check(&bytes).unwrap();
    assert_eq!((facts.width, facts.height), (640, 360));
    assert_eq!(
        (facts.frame_rate, facts.frames, facts.version),
        (30 << 8, 1, 10)
    );
    assert_eq!(facts.imports, ["gfxfontlib.swf"]);
    assert!(check(&movie_with(b"FWS", AS3, &[shape()])).is_ok());
}

#[test]
fn every_script_tag_is_refused_by_name() {
    for (code, name) in [
        (12, "DoAction"),
        (59, "DoInitAction"),
        (72, "DoABC"),
        (82, "DoABC"),
    ] {
        let bytes = movie(&[shape(), tag(code, &[0, 0, 0, 0])]);
        let refusal = check(&bytes).unwrap_err();
        assert!(
            matches!(refusal, Refusal::Script { code: found, name: said, .. } if found == code && said == name),
            "{code}: {refusal:?}"
        );
        assert!(refusal.to_string().contains(&format!("tag {code}")));
    }
}

#[test]
fn script_inside_a_sprite_is_refused_too() {
    let bytes = movie(&[sprite(&[shape(), tag(12, &[0])])]);
    assert!(matches!(
        check(&bytes),
        Err(Refusal::Script { code: 12, .. })
    ));
}

#[test]
fn data_the_player_opens_or_runs_is_refused() {
    for code in [87, 1001, 1003, 1006, 1007, 1009] {
        let bytes = movie(&[tag(code, &[1, 0, 0, 0])]);
        assert!(
            matches!(check(&bytes), Err(Refusal::Outside { code: found, .. }) if found == code),
            "{code}"
        );
    }
}

#[test]
fn clip_actions_in_a_placement_are_refused() {
    for code in [26, 70] {
        let refused = movie(&[tag(code, &[0x80 | 0x02, 0, 1, 0, 1, 0])]);
        assert!(matches!(
            check(&refused),
            Err(Refusal::Script {
                name: "clip actions in a placement",
                ..
            })
        ));
        let plain = movie(&[tag(code, &[0x02, 0, 1, 0, 1, 0])]);
        assert!(check(&plain).is_ok(), "{code}");
    }
}

#[test]
fn a_button_is_refused_only_with_actions() {
    assert!(check(&movie(&[button(&[])])).is_ok());
    assert!(matches!(
        check(&movie(&[button(&[0x07])])),
        Err(Refusal::Script { code: 7, .. })
    ));
    let without = tag(34, &[3, 0, 0, 0, 0, 0]);
    assert!(check(&movie(&[without])).is_ok());
    let with = tag(34, &[3, 0, 0, 6, 0, 0, 0, 0, 0]);
    assert!(matches!(
        check(&movie(&[with])),
        Err(Refusal::Script { code: 34, .. })
    ));
}

#[test]
fn imports_come_only_from_the_games_library_and_icons() {
    for code in [57, 71] {
        let ok = movie(&[
            import(code, "GAMEPAD_ICONS.gfx"),
            import(code, "gfxfontlib.swf"),
        ]);
        assert_eq!(check(&ok).unwrap().imports.len(), 2);
        let refused = movie(&[import(code, "C:/game/update.rpf")]);
        assert!(
            matches!(check(&refused), Err(Refusal::Import { ref name, .. }) if name == "C:/game/update.rpf"),
            "{code}"
        );
    }
}

#[test]
fn only_action_script_3_movies_pass() {
    assert_eq!(
        check(&movie_with(b"GFX", AS2, &[shape()])),
        Err(Refusal::NotActionScript3)
    );
    // FileAttributes not first.
    let mut bytes = movie(&[]);
    let body = tag(32, &[1, 0]);
    bytes.splice(
        8 + STAGE.len() + 4..8 + STAGE.len() + 4,
        body.iter().copied(),
    );
    let length = bytes.len() as u32;
    bytes[4..8].copy_from_slice(&length.to_le_bytes());
    assert_eq!(check(&bytes), Err(Refusal::NotActionScript3));
}

#[test]
fn compressed_and_foreign_files_are_refused() {
    // Scaleform's own compressed header: its plain one with another first byte.
    let mut compressed = *b"GFX";
    compressed[0] = b'C';
    for signature in [b"CWS", &compressed, b"ZWS"] {
        let bytes = movie_with(signature, AS3, &[shape()]);
        assert!(matches!(check(&bytes), Err(Refusal::Compressed(_))));
    }
    assert_eq!(check(b"<html>"), Err(Refusal::NotAMovie));
    assert_eq!(check(b"GF"), Err(Refusal::NotAMovie));
}

#[test]
fn broken_lengths_are_refused() {
    let bytes = movie(&[shape()]);
    let mut short = bytes.clone();
    short.truncate(bytes.len() - 3);
    assert!(matches!(check(&short), Err(Refusal::Length { .. })));
    // A tag whose long length runs past the end of the file.
    let mut long = movie(&[]);
    let end = long.len() - 2;
    long.splice(end..end, tag(32, &[0; 80])[..20].iter().copied());
    let length = long.len() as u32;
    long[4..8].copy_from_slice(&length.to_le_bytes());
    assert!(matches!(
        check(&long),
        Err(Refusal::Truncated { what: "a tag", .. })
    ));
    // A header cut short.
    let mut header = b"GFX\x0a".to_vec();
    header.extend(9u32.to_le_bytes());
    header.push(0x78);
    assert!(matches!(check(&header), Err(Refusal::Truncated { .. })));
}

#[test]
fn a_movie_over_the_limit_is_refused() {
    let big = vec![0u8; limits::MAX_FILE + 1];
    assert!(matches!(check(&big), Err(Refusal::TooBig { .. })));
}

#[test]
fn sprites_nest_only_so_deep() {
    let mut inner = sprite(&[shape()]);
    for _ in 0..limits::MAX_DEPTH {
        inner = sprite(&[inner]);
    }
    assert_eq!(check(&movie(&[inner])), Err(Refusal::TooDeep));
}

#[test]
fn a_movie_name_ends_in_gfx_or_swf() {
    assert!(check_name("hud/speed.gfx").is_ok());
    assert!(check_name("hud/Speed.SWF").is_ok());
    assert!(check_name("hud/speed.png").is_err());
    assert!(check_name("../speed.gfx").is_err());
}

/// The place of the test movies' first tag.
const FIRST_TAG: usize = 8 + STAGE.len() + 4;

#[test]
fn a_movie_is_loaded_as_an_exported_one_whatever_wrote_it() {
    for signature in [b"GFX", b"FWS"] {
        let written = movie_with(signature, AS3, &[shape()]);
        let loaded = as_loaded(&written).expect("a whole movie");
        assert_eq!(&loaded[..4], b"GFX\x0a", "the version stays");
        let first = u16::from_le_bytes([loaded[FIRST_TAG], loaded[FIRST_TAG + 1]]);
        assert_eq!(first >> 6, 1000, "the exporter's tag is first");
        let tag_length = 2 + usize::from(first & 0x3F);
        assert_eq!(loaded[FIRST_TAG + tag_length..], written[FIRST_TAG..]);
        assert_eq!(loaded[8..FIRST_TAG], written[8..FIRST_TAG]);
        // The header's length is right again, and the check takes it.
        assert_eq!(check(&loaded), check(&written));
        // An exported movie stays as it is.
        assert_eq!(as_loaded(&loaded), Some(loaded.clone()));
    }
}

#[test]
fn bytes_that_end_in_the_header_are_no_movie_to_load() {
    let written = movie(&[]);
    for length in 0..FIRST_TAG + 2 {
        assert_eq!(as_loaded(&written[..length]), None, "{length} bytes");
    }
}

#[test]
fn an_exporters_tag_does_not_stand_in_for_file_attributes() {
    let as2 = as_loaded(&movie_with(b"GFX", AS2, &[])).expect("a whole movie");
    assert_eq!(check(&as2), Err(Refusal::NotActionScript3));
}
