// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `animation`: its sample for `tests`, how it reads what older servers left out, and
//! its bone filter (protocol 43).
use super::*;
use crate::resource::Event;
use serde_json::json;

/// The order and the old event's fields it stands for.
pub(super) fn sample() -> (Order, Event) {
    let fields = json!({
        "player": 3, "aiFlags": 0, "ikFlags": 0x8000, "blendInMs": 250,
        "blendOutMs": 0, "filter": 0, "duration": -1, "elapsed": 250,
        "clip": {"dictionary": 0xDEAD_BEEFu32, "clip": 0x1234_5678u32, "phase": 0,
            "rate": 100, "flags": 1, "source": "script"},
    });
    (
        Order::Animation(Animation {
            player: 3,
            clip: Some(crate::clip::Clip::script(0xDEAD_BEEF, 0x1234_5678, 1)),
            ai_flags: 0,
            ik_flags: 0x8000,
            blend_in_ms: 250,
            blend_out_ms: 0,
            filter: 0,
            duration: -1,
            elapsed: 250,
        }),
        Event::new(ANIMATION, vec![fields]).unwrap(),
    )
}

#[test]
fn an_animation_without_ik_flags_or_blends_reads_with_none_and_the_default_blends() {
    let animation: Animation = serde_json::from_value(json!({
        "player": 3, "clip": null, "aiFlags": 1, "duration": -1, "elapsed": 0,
    }))
    .unwrap();
    assert_eq!(animation.ik_flags, 0);
    assert_eq!(
        (animation.blend_in_ms, animation.blend_out_ms),
        (crate::clip::DEFAULT_BLEND_MS, crate::clip::DEFAULT_BLEND_MS)
    );
}

#[test]
fn an_animation_without_a_filter_reads_with_none() {
    let animation: Animation = serde_json::from_value(json!({
        "player": 3, "clip": null, "aiFlags": 1, "duration": -1, "elapsed": 0,
    }))
    .unwrap();
    assert_eq!(animation.filter, 0);
}

#[test]
fn an_animation_s_filter_goes_there_and_back_as_it_is() {
    let Order::Animation(sampled) = sample().0 else {
        unreachable!("the sample is an animation");
    };
    let animation = Animation {
        filter: u32::MAX,
        ..sampled
    };
    let written = serde_json::to_value(&animation).unwrap();
    assert_eq!(written["filter"], json!(u32::MAX));
    let read: Animation = serde_json::from_value(written).unwrap();
    assert_eq!(read, animation);
}
