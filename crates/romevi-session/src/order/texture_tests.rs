// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::packet::ToClient;

#[test]
fn a_texture_map_is_checked_and_keeps_every_bit_of_its_keys() {
    let entry = |original: u64, texture: &str| TextureReplacement {
        original,
        texture: texture.into(),
    };
    let map = TextureReplacements {
        entries: vec![entry(u64::MAX, "ad_summer"), entry(1, "grid-2")],
    };
    assert!(map.checked());
    let packet = ToClient::Order(Order::TextureReplacements(map.clone()));
    let read: ToClient = serde_json::from_str(&serde_json::to_string(&packet).unwrap()).unwrap();
    assert_eq!(read, packet);
    for bad in [
        vec![entry(1, "a"), entry(1, "b")],
        vec![entry(1, "Upper")],
        vec![entry(1, "")],
        vec![entry(1, "dot.dds")],
        vec![entry(1, &"a".repeat(MAX_TEXTURE_NAME + 1))],
    ] {
        assert!(!TextureReplacements { entries: bad }.checked());
    }
    let full = TextureReplacements {
        entries: (0..=MAX_TEXTURE_REPLACEMENTS as u64)
            .map(|key| entry(key, "a"))
            .collect(),
    };
    assert!(!full.checked());
}
