// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::hash_cache::HashCache;
use super::problems::ScanProblem;
use super::scan::Scan;
use super::{Extra, Published, Rules};
use romevi_script::manifest::Manifest;
use romevi_session::assets::Kind;
use romevi_session::assets::header::RSC8_MAGIC;
use romevi_session::assets::limits::ASSET_CHUNK;
use romevi_session::resource::hash;
use std::fs;
use std::path::{Path, PathBuf};

/// A resource folder of its own under the temporary folder, emptied first.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "romevi-assets-{name}-{}-{}",
        std::process::id(),
        crate::app::hub::wall_clock()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path.canonicalize().unwrap()
}

/// A game resource file: its header, then `system` and `graphics` bytes of `fill`.
fn resource_file(version: u32, system: u32, graphics: u32, fill: u8) -> Vec<u8> {
    let mut bytes: Vec<u8> = [RSC8_MAGIC, version, system, graphics]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    bytes.resize(bytes.len() + (system + graphics) as usize, fill);
    bytes
}

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

fn scan(
    root: &Path,
    manifest: &str,
    rules: Rules,
) -> Result<Vec<super::scan::ScannedFile>, ScanProblem> {
    let manifest = Manifest::parse(manifest.as_bytes()).unwrap();
    let mut cache = HashCache::default();
    Scan {
        rules,
        cache: &mut cache,
    }
    .resource(root, &manifest)
}

#[test]
fn a_resource_without_assets_streams_nothing() {
    let root = folder("none");
    assert!(
        scan(&root, "scripts = ['a.lua']", Rules::default())
            .unwrap()
            .is_empty()
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn stream_files_and_data_files_are_checked_hashed_and_described() {
    let root = folder("good");
    let sign = resource_file(0x1F03, 0x100, 0x100, 1);
    let shelf = resource_file(0x1F00, 0x40, 0, 2);
    write(&root, "stream/garage_sign.ztd", &sign);
    write(&root, "stream/props/garage_shelf.zdr", &shelf);
    write(&root, "stream/.hidden", b"skipped");
    write(&root, "data/shelf.zmt", &resource_file(0x2000, 0x10, 0, 3));
    let files = scan(
        &root,
        "replace = ['Garage_Sign.ztd']\ndata_files = [{ file = 'data/shelf.zmt', as = 'zion2/handlinginfo' }]",
        Rules::default(),
    )
    .unwrap();
    let described: Vec<(&str, Kind, bool, Option<&str>)> = files
        .iter()
        .map(|one| {
            (
                one.file.path.as_str(),
                one.file.kind,
                one.file.replace,
                one.file.game_name.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            ("stream/garage_sign.ztd", Kind::Texture, true, None),
            ("stream/props/garage_shelf.zdr", Kind::Model, false, None),
            (
                "data/shelf.zmt",
                Kind::Data,
                false,
                Some("zion2/handlinginfo")
            ),
        ]
    );
    assert_eq!(files[0].file.hash, hash(&sign));
    assert_eq!(files[0].file.size, sign.len() as u64);
    assert!(files[1].disk.starts_with(&root));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_clip_dictionary_named_with_at_signs_is_streamed_and_others_are_not() {
    let root = folder("clips");
    write(
        &root,
        "stream/anims/your@clip@dictionary.zcd",
        &resource_file(0x1F00, 0x40, 0, 4),
    );
    let files = scan(&root, "", Rules::default()).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file.path, "stream/anims/your@clip@dictionary.zcd");
    assert_eq!(files[0].file.kind, Kind::Animation);
    assert_eq!(files[0].file.game_key(), "zcd:your@clip@dictionary");
    write(
        &root,
        "stream/sign@one.ztd",
        &resource_file(0x1F03, 0x40, 0, 5),
    );
    assert!(scan(&root, "", Rules::default()).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn each_broken_rule_stops_the_resource_with_its_reason() {
    let root = folder("broken");
    let good = resource_file(0x1F00, 0x10, 0, 1);
    let refused = |files: &[(&str, &[u8])], manifest: &str, rules: Rules| -> String {
        let _ = fs::remove_dir_all(root.join("stream"));
        let _ = fs::remove_dir_all(root.join("data"));
        for (path, bytes) in files {
            write(&root, path, bytes);
        }
        scan(&root, manifest, rules).unwrap_err().to_string()
    };
    let off = Rules {
        enabled: false,
        ..Rules::default()
    };
    assert!(refused(&[("stream/a.ztd", &good)], "", off).contains("enabled = false"));
    let no_replace = Rules {
        replace: false,
        ..Rules::default()
    };
    assert!(
        refused(
            &[("stream/a.ztd", &good)],
            "replace = ['a.ztd']",
            no_replace
        )
        .contains("replace = false")
    );
    assert!(refused(&[("stream/a.lua", b"code")], "", Rules::default()).contains("a.lua"));
    assert!(
        refused(
            &[("stream/a.ztd", b"not a resource at all")],
            "",
            Rules::default()
        )
        .contains("RSC8")
    );
    let truncated = &good[..good.len() - 1];
    assert!(refused(&[("stream/a.ztd", truncated)], "", Rules::default()).contains("header says"));
    assert!(
        refused(
            &[("stream/a.ztd", &good)],
            "replace = ['b.ztd']",
            Rules::default()
        )
        .contains("`replace` names b.ztd")
    );
    let small = Rules {
        max_file: 8,
        ..Rules::default()
    };
    assert!(refused(&[("stream/a.ztd", &good)], "", small).contains("at most"));
    let other = resource_file(0x1F00, 0x10, 0, 9);
    assert!(
        refused(
            &[("stream/a.ztd", &good), ("stream/b/a.ztd", &other)],
            "",
            Rules::default()
        )
        .contains("same game asset")
    );
    assert!(
        refused(
            &[],
            "data_files = [{ file = 'data/x.zmt', as = 'x/y' }]",
            Rules::default()
        )
        .contains("does not exist")
    );
    assert!(
        refused(
            &[("data/x.xml", b"<a><b></a>")],
            "data_files = [{ file = 'data/x.xml', as = 'common:/data/x.xml' }]",
            Rules::default()
        )
        .contains("well-formed")
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn published_assets_serve_the_index_and_files_in_pieces_from_disk() {
    let root = folder("served");
    let big = resource_file(0x1F00, (ASSET_CHUNK as u32) * 2, 0, 7);
    write(&root, "stream/big.zdr", &big);
    let files = scan(&root, "", Rules::default()).unwrap();
    let published = Published::build([("garage", files.as_slice())], Extra::default()).unwrap();
    let frame = published.frame();
    let version = published.version().unwrap().to_owned();
    assert!(frame.starts_with("ASSETS ") && frame.ends_with(&version));
    let index = published.piece(&version, 0).unwrap();
    let parsed = romevi_session::assets::AssetIndex::parse(&index).unwrap();
    assert_eq!(parsed.resources[0].name, "garage");
    // The file comes in pieces of at most ASSET_CHUNK, from any offset.
    let hash = parsed.resources[0].files[0].hash.clone();
    let mut fetched = Vec::new();
    while fetched.len() < big.len() {
        let piece = published.piece(&hash, fetched.len() as u64).unwrap();
        assert!(piece.len() <= ASSET_CHUNK);
        fetched.extend(piece);
    }
    assert_eq!(fetched, big);
    assert!(published.piece(&hash, big.len() as u64).is_err());
    assert!(published.piece(&"0".repeat(64), 0).is_err());
    assert_eq!(
        published.find("BIG").map(|(owner, _)| owner),
        Some("garage")
    );
    // A file changed under its running resource is no longer served.
    fs::write(root.join("stream/big.zdr"), b"changed").unwrap();
    assert!(published.piece(&hash, 0).is_err());
    assert_eq!(Published::default().frame(), "ASSETS 0 -");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_tools_check_a_resource_and_survey_a_folder() {
    let root = folder("tools");
    write(&root, "manifest.toml", b"scripts = ['server.lua']");
    write(
        &root,
        "stream/garage_shelf.zdr",
        &resource_file(0x1F00, 0x40, 0, 2),
    );
    write(
        &root,
        "stream/garage_sign.ztd",
        &resource_file(0x1F03, 0x40, 0, 3),
    );
    let text = super::tools::check_resource(&root).unwrap();
    assert!(text.contains("model") && text.contains("stream/garage_shelf.zdr"));
    assert!(text.contains("2 files") && text.contains("archetype files: 0"));
    write(
        &root,
        "stream/garage_shelf.ztyp",
        &resource_file(0x1F02, 0x40, 0, 4),
    );
    let text = super::tools::check_resource(&root).unwrap();
    assert!(text.contains("3 files") && text.contains("archetype files: 1"));
    write(&root, "stream/run.lua", b"print(1)");
    assert!(
        super::tools::check_resource(&root)
            .unwrap_err()
            .contains("run.lua")
    );
    let found = super::tools::survey(&root.join("stream")).unwrap();
    assert_eq!(found["ztd"].versions.get(&0x1F03), Some(&1));
    assert_eq!(found["zdr"].files, 1);
    assert!(!found.contains_key("lua"));
    assert!(super::tools::survey_text(&found).contains(".ztd: 1 files"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_patch_changes_scalars_past_the_header_and_nothing_else() {
    use super::patch::{Edit, Scalar, apply, parse_edit};
    let mut bytes = resource_file(0x1F03, 0x40, 0, 0);
    let before = bytes.clone();
    let edits = [
        parse_edit("0x20:f32=1.5").unwrap(),
        parse_edit("40:u16=513").unwrap(),
    ];
    assert_eq!(
        edits[0],
        Edit {
            offset: 0x20,
            value: Scalar::F32(1.5)
        }
    );
    let said = apply(&mut bytes, &edits).unwrap();
    assert_eq!(said[0], "0x20: 00000000 -> 0000c03f");
    assert_eq!(&bytes[0x20..0x24], &1.5f32.to_le_bytes());
    assert_eq!(&bytes[40..42], &[1, 2]);
    let changed: Vec<usize> = (0..bytes.len())
        .filter(|&i| bytes[i] != before[i])
        .collect();
    assert_eq!(changed, [0x22, 0x23, 40, 41]);
    // The header stays; nothing past the end; only a game resource.
    assert!(
        apply(&mut bytes, &[parse_edit("4:u32=1").unwrap()])
            .unwrap_err()
            .contains("header")
    );
    assert!(
        apply(&mut bytes, &[parse_edit("0x4E:u32=1").unwrap()])
            .unwrap_err()
            .contains("past")
    );
    assert!(apply(&mut b"plain text file".to_vec(), &edits).is_err());
    assert!(apply(&mut bytes, &[]).is_err());
    for refused in [
        "0x20",
        "0x20:f32",
        "0x20:f64=1",
        "zz:u8=1",
        "0x20:u8=300",
        "0x20:f32=inf",
    ] {
        assert!(parse_edit(refused).is_err(), "{refused}");
    }
}

#[test]
fn a_patch_writes_a_new_file_and_never_the_source() {
    use super::patch::{parse_edit, patch_file};
    let root = folder("patch");
    let source = root.join("handlinginfo.zmt");
    fs::write(&source, resource_file(0x1F03, 0x40, 0, 7)).unwrap();
    let out = root.join("patched.zmt");
    let edits = [parse_edit("0x30:u8=9").unwrap()];
    patch_file(&source, &out, &edits).unwrap();
    assert_eq!(fs::read(&out).unwrap()[0x30], 9);
    assert_eq!(fs::read(&source).unwrap()[0x30], 7);
    assert!(
        patch_file(&source, &out, &edits)
            .unwrap_err()
            .contains("exists")
    );
    assert!(patch_file(&source, &source, &edits).is_err());
}

/// A DDS file: `width` x `height` of the legacy code `four_cc` (block compressed), `levels`
/// levels, `element` bytes a 4 x 4 block.
fn dds_file(width: u32, height: u32, four_cc: &[u8; 4], element: u64, levels: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; 128];
    for (at, value) in [
        (0, u32::from_le_bytes(*b"DDS ")),
        (4, 124),
        (12, height),
        (16, width),
        (28, levels),
        (84, u32::from_le_bytes(*four_cc)),
    ] {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    let data: u64 = (0..levels)
        .map(|level| {
            let along = |side: u32| u64::from((side >> level).max(1).div_ceil(4));
            along(width) * along(height) * element
        })
        .sum();
    bytes.resize(128 + data as usize, 7);
    bytes
}

#[test]
fn a_streamed_texture_is_checked_whole_and_its_shape_is_told() {
    let root = folder("dds");
    write(&root, "manifest.toml", b"replace = ['road_sign_a.dds']");
    write(
        &root,
        "stream/ad_summer.dds",
        &dds_file(64, 64, b"DXT1", 8, 1),
    );
    write(
        &root,
        "stream/road_sign_a.dds",
        &dds_file(256, 256, b"DXT5", 16, 1),
    );
    let manifest = "replace = ['road_sign_a.dds']";
    let files = scan(&root, manifest, Rules::default()).unwrap();
    assert_eq!(files.len(), 2);
    assert!(
        files
            .iter()
            .all(|scanned| scanned.file.kind == Kind::Texture)
    );
    assert!(files[1].file.replace && !files[0].file.replace);
    let text = super::tools::check_resource(&root).unwrap();
    assert!(
        text.contains("64 x 64 BC1, 1 level, small texture"),
        "{text}"
    );
    assert!(
        text.contains("256 x 256 BC3, 1 level, small texture"),
        "{text}"
    );
    write(&root, "stream/big.dds", &dds_file(512, 512, b"DXT5", 16, 8));
    let refused = scan(&root, manifest, Rules::default())
        .unwrap_err()
        .to_string();
    assert!(refused.contains("stream/big.dds"), "{refused}");
    assert!(refused.ends_with("save it without mip levels"), "{refused}");
    fs::write(root.join("stream/big.dds"), b"DDS not really").unwrap();
    let refused = scan(&root, manifest, Rules::default())
        .unwrap_err()
        .to_string();
    assert!(refused.contains("not a DDS file"), "{refused}");
    fs::remove_dir_all(&root).unwrap();
}
