// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's game movies are checked when it starts.

use crate::resources::tests::Fixture;

/// A movie of a 640 x 360 stage at 30 frames a second, `FileAttributes` for ActionScript 3, then
/// `tags`, then the end tag.
fn movie(tags: &[u8]) -> Vec<u8> {
    let mut body = vec![0x78, 0x00, 0x06, 0x40, 0x00, 0x00, 0x0E, 0x10, 0x00];
    body.extend([0, 30, 1, 0]);
    body.extend([0x44, 0x11, 0x08, 0, 0, 0]);
    body.extend(tags);
    body.extend([0, 0]);
    let mut out = b"GFX\x0a".to_vec();
    out.extend(((body.len() + 8) as u32).to_le_bytes());
    out.extend(body);
    out
}

/// `DoABC` (tag 82) with four bytes.
const DO_ABC: [u8; 6] = [0x84, 0x14, 0, 0, 0, 0];

#[test]
fn a_movie_with_script_keeps_its_resource_from_starting_and_the_tag_is_named() {
    let fixture = Fixture::new();
    fixture.resource(
        "hud",
        "scripts = ['server.lua']\ngfx_movies = ['hud/speed.gfx']",
        "",
    );
    fixture.resource(
        "scripted",
        "scripts = ['server.lua']\ngfx_movies = ['hud/speed.gfx']",
        "",
    );
    fixture.resource(
        "missing",
        "scripts = ['server.lua']\ngfx_movies = ['hud/none.gfx']",
        "",
    );
    for (name, bytes) in [("hud", movie(&[])), ("scripted", movie(&DO_ABC))] {
        std::fs::create_dir_all(fixture.0.join(name).join("hud")).unwrap();
        std::fs::write(fixture.0.join(name).join("hud/speed.gfx"), bytes).unwrap();
    }
    let host = fixture.host(&["hud", "scripted", "missing"]);
    assert_eq!(host.runtime.names(), ["hud"]);
    let why = |name: &str| {
        host.failed
            .iter()
            .find(|(failed, _)| failed == name)
            .map(|(_, why)| why.clone())
            .unwrap()
    };
    let scripted = why("scripted");
    assert!(
        scripted
            .starts_with("its game movie hud/speed.gfx cannot be used: it holds DoABC (tag 82)"),
        "{scripted}"
    );
    assert!(
        why("missing").contains("hud/none.gfx, which does not exist"),
        "{}",
        why("missing")
    );
}

#[test]
fn a_changed_movie_changes_the_resource_s_version() {
    let fixture = Fixture::new();
    fixture.resource(
        "hud",
        "scripts = ['server.lua']\ngfx_movies = ['speed.gfx']",
        "",
    );
    std::fs::write(fixture.0.join("hud/speed.gfx"), movie(&[])).unwrap();
    let first = fixture.host(&["hud"]).bundles[0].info.version_hash.clone();
    std::fs::write(fixture.0.join("hud/speed.gfx"), movie(&[0x40, 0x00])).unwrap();
    let second = fixture.host(&["hud"]).bundles[0].info.version_hash.clone();
    assert_ne!(first, second);
}
