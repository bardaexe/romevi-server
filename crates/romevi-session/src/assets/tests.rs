// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::header::{
    HEADER_LEN, HeaderProblem, RSC8_MAGIC, SECTION_BLOCK, check_resource, check_text,
};
use super::kind::{Kind, extension_of};
use super::name::{NameProblem, check_as, check_data_path, check_leaf, check_stream_path, stem};
use super::state::{Failure, Report, State};
use super::{AssetFile, AssetIndex, ResourceAssets};
use crate::resource::hash;

/// A header with `version`, a system and a graphics section of the given sizes.
fn header(version: u32, system: u32, graphics: u32) -> Vec<u8> {
    [RSC8_MAGIC, version, system, graphics]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect()
}

/// The length of a file whose header says `system` and `graphics`.
fn length(system: u32, graphics: u32) -> u64 {
    HEADER_LEN as u64 + u64::from(system) + u64::from(graphics)
}

#[test]
fn a_good_texture_dictionary_passes_and_its_flags_are_not_sizes() {
    // Flags in the low four bits and the system word's top bit are not part of the sizes.
    let system = 0x8000_0000 | 0x200 | 0x3;
    let graphics = 0x2_0000 | 0x5;
    let file = header(0x1F35, system, graphics);
    let checked = check_resource("ztd", &file, length(0x200, 0x2_0000)).unwrap();
    assert_eq!((checked.system, checked.graphics), (0x200, 0x2_0000));
    assert_eq!(checked.generation(), 0x1F);
}

#[test]
fn every_broken_header_is_refused_with_its_reason() {
    let good = header(0x1F00, 0x100, 0x100);
    assert_eq!(
        check_resource("ztd", &good[..8], 0x210),
        Err(HeaderProblem::Short)
    );
    let mut magic = good.clone();
    magic[0] = b'X';
    assert_eq!(
        check_resource("ztd", &magic, 0x210),
        Err(HeaderProblem::Magic)
    );
    assert_eq!(
        check_resource("ztd", &header(0x2000, 0x100, 0x100), 0x210),
        Err(HeaderProblem::Version(0x2000))
    );
    // Sizes that do not add up to the file: truncated, or with bytes after the sections.
    for actual in [0x20F, 0x211] {
        assert_eq!(
            check_resource("ztd", &good, actual),
            Err(HeaderProblem::Length {
                declared: 0x210,
                actual
            })
        );
    }
    // A section above 64 KiB that is not whole blocks.
    let unpadded = (SECTION_BLOCK + 0x10) as u32;
    assert_eq!(
        check_resource("zdr", &header(0x1F00, unpadded, 0), length(unpadded, 0)),
        Err(HeaderProblem::Unpadded("system"))
    );
    assert_eq!(
        check_resource(
            "zdr",
            &header(0x1F00, 0x10, unpadded),
            length(0x10, unpadded)
        ),
        Err(HeaderProblem::Unpadded("graphics"))
    );
}

#[test]
fn an_unsurveyed_kind_is_checked_for_layout_but_not_for_its_version() {
    let file = header(0x4100, 0x100, 0);
    assert!(check_resource("zcd", &file, length(0x100, 0)).is_ok());
    assert!(check_resource("ztd", &file, length(0x100, 0)).is_err());
}

#[test]
fn text_data_must_be_utf8_xml_and_small() {
    assert!(check_text("\u{feff}  <?xml version=\"1.0\"?><a/>".as_bytes()).is_ok());
    assert_eq!(check_text(b"plain"), Err(HeaderProblem::NotXml));
    assert_eq!(check_text(&[0xFF, 0xFE]), Err(HeaderProblem::NotText));
    assert_eq!(check_text(b"<a>\0</a>"), Err(HeaderProblem::NotText));
    let large = vec![b'<'; 4 * 1024 * 1024 + 1];
    assert_eq!(check_text(&large), Err(HeaderProblem::TextTooLarge));
}

#[test]
fn leaf_names_follow_the_rules() {
    assert_eq!(check_leaf("garage_shelf.zdr").unwrap().kind, Kind::Model);
    assert_eq!(check_leaf("Sign-01.ZTD").unwrap().kind, Kind::Texture);
    assert!(matches!(
        check_leaf("two.dots.ztd"),
        Err(NameProblem::Dots(_))
    ));
    assert!(matches!(check_leaf("noext"), Err(NameProblem::Dots(_))));
    assert!(matches!(check_leaf(".ztd"), Err(NameProblem::NoStem(_))));
    assert!(matches!(
        check_leaf("café.ztd"),
        Err(NameProblem::Character(_, 'é'))
    ));
    assert!(matches!(
        check_leaf("a b.ztd"),
        Err(NameProblem::Character(_, ' '))
    ));
    assert!(matches!(
        check_leaf("CON.ztd"),
        Err(NameProblem::Reserved(_))
    ));
    assert!(matches!(
        check_leaf("lpt9.zdr"),
        Err(NameProblem::Reserved(_))
    ));
    let long = format!("{}.ztd", "a".repeat(77));
    assert!(matches!(
        check_leaf(&long),
        Err(NameProblem::NameTooLong(_))
    ));
    assert!(check_leaf(&format!("{}.ztd", "a".repeat(76))).is_ok());
}

#[test]
fn only_a_clip_dictionary_may_hold_the_at_sign() {
    assert_eq!(check_leaf("a@b@c.zcd").unwrap().kind, Kind::Animation);
    assert_eq!(
        check_leaf("Your@Dictionary.ZCD").unwrap().kind,
        Kind::Animation
    );
    assert!(!check_leaf("a@b@c.zcd").unwrap().registers);
    for name in ["a@b.ztd", "a@b.zdr", "a@b.ztyp"] {
        assert!(
            matches!(check_leaf(name), Err(NameProblem::Character(_, '@'))),
            "{name}"
        );
    }
    assert!(check_stream_path("stream/anims/a@b@c.zcd").is_ok());
    assert!(matches!(
        check_stream_path("stream/a@b/c.zcd"),
        Err(NameProblem::Folder(_))
    ));
    assert_eq!(stem("Your@Dictionary.zcd"), "your@dictionary");
}

#[test]
fn a_clip_dictionary_keeps_its_at_sign_in_the_index() {
    let clips = file(
        "stream/anims/Your@Dictionary.zcd",
        Kind::Animation,
        b"clips",
    );
    assert_eq!(clips.game_key(), "zcd:your@dictionary");
    let built = index(vec![("my-anims", vec![clips])]);
    assert!(built.check().is_ok());
    assert_eq!(AssetIndex::parse(&built.encode().unwrap()).unwrap(), built);
}

#[test]
fn code_and_unknown_kinds_are_never_assets() {
    for name in [
        "a.zscript",
        "a.gfx",
        "a.dll",
        "a.exe",
        "a.asi",
        "a.lua",
        "a.js",
        "a.png",
    ] {
        assert!(
            matches!(check_leaf(name), Err(NameProblem::Extension(_))),
            "{name}"
        );
    }
    assert!(extension_of("a.ZCD").is_some_and(|known| known.kind == Kind::Animation));
}

#[test]
fn stream_paths_stay_in_stream_and_within_the_depth() {
    assert!(check_stream_path("stream/garage_shelf.zdr").is_ok());
    assert!(check_stream_path("stream/props/big-ones/garage_shelf.ztyp").is_ok());
    for bad in [
        "garage_shelf.zdr",
        "data/garage_shelf.zdr",
        "stream//a.zdr",
        "stream/../a.zdr",
        "stream/a.b/c.zdr",
    ] {
        assert!(check_stream_path(bad).is_err(), "{bad}");
    }
    let deep = format!("stream/{}a.zdr", "f/".repeat(9));
    assert!(matches!(
        check_stream_path(&deep),
        Err(NameProblem::TooDeep(_))
    ));
    let long = format!("stream/{}/a.zdr", "f".repeat(180));
    assert!(matches!(
        check_stream_path(&long),
        Err(NameProblem::PathTooLong(_))
    ));
    // Text data is for `data_files` only.
    assert!(check_stream_path("stream/a.meta").is_err());
    assert!(check_data_path("data/a.meta").is_ok());
    assert!(check_data_path("data/a.zmt").is_ok());
    assert!(check_data_path("data/a.ztd").is_err());
}

#[test]
fn as_names_are_keys_not_paths() {
    assert_eq!(
        check_as("Zion2/HandlingInfo").unwrap(),
        "zion2/handlinginfo"
    );
    assert_eq!(
        check_as("common:/data/dlclist.xml").unwrap(),
        "common:/data/dlclist.xml"
    );
    for bad in [
        "", "/abs", "a/../b", "a//b", "./a", "a\\b", ":/a", "c d", "a:/b:/c",
    ] {
        assert!(check_as(bad).is_err(), "{bad}");
    }
    assert!(check_as(&"a".repeat(129)).is_err());
    assert_eq!(stem("Garage_Shelf.ZDR"), "garage_shelf");
}

fn file(path: &str, kind: Kind, content: &[u8]) -> AssetFile {
    AssetFile {
        path: path.into(),
        kind,
        size: content.len() as u64,
        hash: hash(content),
        replace: false,
        game_name: None,
    }
}

fn index(resources: Vec<(&str, Vec<AssetFile>)>) -> AssetIndex {
    AssetIndex {
        resources: resources
            .into_iter()
            .map(|(name, files)| ResourceAssets {
                name: name.into(),
                files,
            })
            .collect(),
    }
}

#[test]
fn an_index_round_trips_and_names_its_files() {
    let mut data = file("data/shelf.zmt", Kind::Data, b"tuning");
    data.game_name = Some("zion2/handlinginfo".into());
    let mut sign = file("stream/garage_sign.ztd", Kind::Texture, b"sign");
    sign.replace = true;
    let built = index(vec![(
        "my-garage",
        vec![sign, file("stream/shelf.zdr", Kind::Model, b"shelf"), data],
    )]);
    let bytes = built.encode().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains("\"as\":\"zion2/handlinginfo\""), "{text}");
    assert!(text.contains("\"replace\":true"), "{text}");
    assert_eq!(AssetIndex::parse(&bytes).unwrap(), built);
    assert_eq!(built.size(), 4 + 5 + 6);
    assert_eq!(built.files().count(), 3);
}

#[test]
fn an_index_refuses_what_is_out_of_bounds() {
    let refused = |built: AssetIndex| assert!(built.encode().is_err());
    // A kind that does not match the extension.
    refused(index(vec![(
        "a",
        vec![file("stream/x.ztd", Kind::Model, b"x")],
    )]));
    // A data file without `as`, and an asset with one.
    refused(index(vec![(
        "a",
        vec![file("data/x.zmt", Kind::Data, b"x")],
    )]));
    let mut named = file("stream/x.ztd", Kind::Texture, b"x");
    named.game_name = Some("x".into());
    refused(index(vec![("a", vec![named])]));
    // An empty file, a path twice, a bad resource name.
    refused(index(vec![(
        "a",
        vec![file("stream/x.ztd", Kind::Texture, b"")],
    )]));
    refused(index(vec![(
        "a",
        vec![
            file("stream/x.ztd", Kind::Texture, b"x"),
            file("stream/X.ztd", Kind::Texture, b"x"),
        ],
    )]));
    refused(index(vec![(
        "Bad Name",
        vec![file("stream/x.ztd", Kind::Texture, b"x")],
    )]));
    // Two resources claiming one name with different content; the same content is fine.
    refused(index(vec![
        ("a", vec![file("stream/x.ztd", Kind::Texture, b"one")]),
        ("b", vec![file("stream/y/x.ztd", Kind::Texture, b"two")]),
    ]));
    assert!(
        index(vec![
            ("a", vec![file("stream/x.ztd", Kind::Texture, b"one")]),
            ("b", vec![file("stream/y/x.ztd", Kind::Texture, b"one")]),
            ("c", vec![file("stream/x.zdr", Kind::Model, b"two")]),
        ])
        .encode()
        .is_ok()
    );
    assert!(AssetIndex::parse(b"{\"resources\":[],\"extra\":1}").is_err());
}

#[test]
fn a_report_drops_what_does_not_add_up() {
    let report = Report {
        state: State::Downloading,
        bytes: 20,
        total: 10,
        failure: Some(Failure::Hash),
    }
    .checked();
    assert_eq!((report.bytes, report.failure), (10, None));
    let refused = Report {
        state: State::Refused,
        failure: Some(Failure::Declined),
        ..Report::default()
    };
    assert_eq!(refused.checked().failure, Some(Failure::Declined));
    assert_eq!(Failure::Build.word(), "build");
    assert_eq!(State::Restart.word(), "restart");
    assert_eq!(Kind::from_word("animation"), Some(Kind::Animation));
}
