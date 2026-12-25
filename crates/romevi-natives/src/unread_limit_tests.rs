// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each index whose handler's bound is not read yet is held to what any index of its kind must
//! be (`limits/unread.rs`): refused one past each bound, kept at the bounds, on the server and
//! again in the game.

use serde_json::json;

use crate::index_limit_tests::{given, named};
use crate::{Kind, Scratch, UNREAD_LIMITS, marshal, prepare};

/// The highest player index.
const LAST_PLAYER: f64 = 255.0;

/// `(native, parameter, least, most)` for every limit, in the file's order.
const HELD: &[(&str, &str, f64, Option<f64>)] = &[
    ("RESET_PLAYER_INPUT_GAIT", "player", 0.0, Some(LAST_PLAYER)),
    (
        "_RESET_PLAYER_HEALTH_RECHARGE",
        "player",
        0.0,
        Some(LAST_PLAYER),
    ),
    ("_ADD_MEMBER_TO_AI_GROUP", "i1", 0.0, None),
    (
        "_NUM_PIXELS_VISIBLE_AT_TRACKED_POINT",
        "iTrackedPoint",
        0.0,
        None,
    ),
    ("SET_TRACKED_POINT_INFO", "point", 0.0, None),
    ("IS_TRACKED_POINT_VISIBLE", "point", 0.0, None),
    ("DESTROY_TRACKED_POINT", "point", 0.0, None),
];

#[test]
fn every_unread_index_is_held_to_its_kinds_bounds() {
    assert_eq!(UNREAD_LIMITS.len(), HELD.len());
    for (limit, &(native, parameter, least, most)) in UNREAD_LIMITS.iter().zip(HELD) {
        assert_eq!(limit.native, native);
        let own = &named(native).parameters[limit.parameter];
        assert_eq!(own.name, parameter, "{native}");
        assert_eq!(
            own.kind,
            Kind::Int32,
            "{native}.{parameter}: a whole number"
        );
        assert_eq!(
            (limit.minimum, limit.maximum),
            (Some(least), most),
            "{native}"
        );
        assert!(named(native).refusal().is_none(), "{native} is callable");
    }
}

/// Whether the game refuses `value` for `limit`'s parameter in a forged wire, signed or in its
/// unsigned form.
fn the_game_refuses(native: &crate::Native, at: usize, value: f64) -> bool {
    let unsigned = f64::from(value as i32 as u32);
    [value, unsigned].into_iter().all(|forged| {
        let mut wire = prepare(native, &given(native, at, 0.0)).unwrap();
        wire[at] = json!(forged);
        let mut scratch = Scratch::heap(native.scratch_bytes());
        marshal(native, &wire, &mut scratch).is_err()
    })
}

#[test]
fn a_value_past_a_bound_is_refused_and_the_bounds_kept() {
    for limit in UNREAD_LIMITS {
        let native = named(limit.native);
        let at = limit.parameter;
        let least = limit.minimum.unwrap();
        let mut kept = vec![least];
        let mut refused = vec![least - 1.0, f64::from(i32::MIN)];
        match limit.maximum {
            Some(most) => {
                kept.push(most);
                refused.push(most + 1.0);
            }
            None => kept.push(f64::from(i32::MAX)),
        }
        for value in kept {
            assert!(
                prepare(native, &given(native, at, value)).is_ok(),
                "{} {value}",
                limit.native
            );
        }
        for value in refused {
            let error = prepare(native, &given(native, at, value)).unwrap_err();
            assert!(
                error.contains("may not be"),
                "{} {value}: {error}",
                limit.native
            );
            assert!(
                the_game_refuses(native, at, value),
                "{} {value}",
                limit.native
            );
        }
    }
}
