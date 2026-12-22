// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::assets::dds::{
    FORMATS, MAX_SIDE, MIN_SIDE, chain_to_four, family, level_bytes,
};

/// Every side a streamed texture may have.
fn sides() -> impl Iterator<Item = u32> + Clone {
    (MIN_SIDE.ilog2()..=MAX_SIDE.ilog2()).map(|log2| 1 << log2)
}

#[test]
fn every_texture_the_server_takes_makes_a_class_of_its_family_in_the_game() {
    let mut checked = 0;
    for width in sides() {
        for height in sides() {
            for format in FORMATS {
                for levels in [1, chain_to_four(width, height)] {
                    let Ok(chosen) = family(width, height, format, levels) else {
                        continue;
                    };
                    let shape = romevi_game::texture_store::class::Shape {
                        width,
                        height,
                        format: format.dxgi,
                        element_bytes: format.element_bytes,
                        block: format.block,
                        levels,
                        family: build::class_family(chosen),
                    };
                    let class = romevi_game::texture_store::class::Class::new(&shape);
                    assert!(class.is_ok(), "{shape:?}: {class:?}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 1000, "{checked}");
    // The data of one level is what the tiling reads of it.
    assert_eq!(level_bytes(64, 64, FORMATS[0], 0), 64 * 64 * 4);
}

fn file(stem: &str, hash: char, replace: bool) -> (String, String, PathBuf, bool) {
    (
        stem.to_owned(),
        hash.to_string().repeat(64),
        PathBuf::new(),
        replace,
    )
}

#[test]
fn the_servers_map_binds_first_and_each_texture_binds_its_own_name() {
    let mut textures = Textures {
        files: vec![file("ad_summer", 'a', false), file("road_sign", 'b', true)],
        map: vec![
            TextureReplacement {
                original: 0xC78E_6FB4_22B9_9E99,
                texture: "ad_summer".into(),
            },
            TextureReplacement {
                original: 7,
                texture: "not_streamed".into(),
            },
        ],
        ..Textures::default()
    };
    textures.bind();
    let summer = build::content_key(&"a".repeat(64));
    let sign = build::content_key(&"b".repeat(64));
    assert_eq!(
        textures.bindings,
        [
            Binding {
                name: 0xC78E_6FB4_22B9_9E99,
                content: summer,
                listed: true,
            },
            Binding {
                name: romevi_natives::texture_key("ad_summer"),
                content: summer,
                listed: false,
            },
            Binding {
                name: romevi_natives::texture_key("road_sign"),
                content: sign,
                listed: true,
            },
        ]
    );
    assert!(textures.dirty);
    textures.dirty = false;
    textures.bind();
    assert!(!textures.dirty, "the same bindings change nothing");
}

#[test]
fn the_state_follows_the_textures() {
    let mut textures = Textures::default();
    assert!(!textures.pending());
    textures.bindings.push(Binding {
        name: 1,
        content: 2,
        listed: false,
    });
    assert!(textures.pending());
    textures.progress = Some(Progress::Ready);
    assert!(!textures.pending());
    textures.progress = Some(Progress::Restart);
    assert!(textures.restart());
    textures.progress = Some(Progress::Refused("no"));
    assert_eq!(textures.refused(), Some("no"));
    textures.building = 1;
    assert!(textures.pending());
}
