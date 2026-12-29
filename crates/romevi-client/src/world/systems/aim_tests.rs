// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::features::Features;
use romevi_session::features::aim::{AIM_ASSIST, AimAssist, MODES, PLAYERS_OWN};

use super::aim::{due, wanted};
use super::law::LAW_EVERY;

/// Features with `aim_assist` `on` or off and `preset`.
fn features(on: bool, preset: &str) -> Features {
    let mut features = Features::default();
    features.systems.insert(AIM_ASSIST.to_owned(), on);
    features.aim_assist = Some(AimAssist {
        preset: preset.to_owned(),
        strength: 100,
    });
    features
}

#[test]
fn the_mode_is_forced_only_where_the_server_decides_it() {
    assert_eq!(wanted(None), None, "no server");
    assert_eq!(wanted(Some(&Features::default())), None, "an older server");
    assert_eq!(wanted(Some(&features(true, PLAYERS_OWN))), None);
    assert_eq!(wanted(Some(&features(false, PLAYERS_OWN))), Some(2));
    for (preset, mode) in MODES {
        assert_eq!(wanted(Some(&features(true, preset))), Some(mode));
    }
}

#[test]
fn the_mode_is_told_on_a_change_again_while_forced_and_given_back_once() {
    let now = Instant::now();
    assert!(!due(None, None, now), "never forced: left alone");
    assert!(due(None, Some(2), now));
    let told = Some((2, now));
    assert!(!due(told, Some(2), now + Duration::from_millis(500)));
    assert!(due(told, Some(2), now + LAW_EVERY));
    assert!(due(told, Some(0), now), "another preset");
    assert!(due(told, None, now), "the player's own again");
}
