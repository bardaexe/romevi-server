// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use romevi_session::action;

use super::game::{AIM, ATTACK, DUCK, JUMP, SPRINT, flags_cut_short, flags_go_on, flags_start};

#[test]
fn the_actions_are_their_names_hashes() {
    for (action, name) in [
        (JUMP, "INPUT_JUMP"),
        (ATTACK, "INPUT_ATTACK"),
        (AIM, "INPUT_AIM"),
        (SPRINT, "INPUT_SPRINT"),
        (DUCK, "INPUT_DUCK"),
    ] {
        assert_eq!(action, romevi_natives::joaat(name), "{name}");
    }
}

#[test]
fn a_roll_starts_only_on_foot_and_on_the_ground() {
    assert!(flags_start(0));
    assert!(flags_start(action::AIMING | action::CROUCHING));
    for flag in [
        action::JUMPING,
        action::IN_AIR,
        action::SWIMMING,
        action::CLIMBING,
        action::RAGDOLL,
    ] {
        assert!(!flags_start(flag), "{flag}");
    }
    assert!(flags_go_on(action::IN_AIR), "a roll over a kerb goes on");
    assert!(!flags_go_on(action::SWIMMING));
    assert!(flags_cut_short(action::RAGDOLL) && flags_cut_short(action::DEAD));
    assert!(
        !flags_cut_short(action::CLIMBING),
        "a climb lets the pose go, not at once"
    );
}
