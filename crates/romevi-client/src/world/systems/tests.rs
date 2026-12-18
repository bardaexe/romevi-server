// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::features::{Features, SYSTEMS};
use serde_json::{Value, json};

use super::controls::{self, CONTROLS, PHONE, WEAPON_WHEEL};
use super::law::{self, LAW_EVERY, Law};

/// The server's features with `systems` named (the rest at their defaults).
fn features(systems: &[(&str, bool)]) -> Features {
    let systems: serde_json::Map<String, Value> = systems
        .iter()
        .map(|(name, on)| ((*name).to_owned(), json!(on)))
        .collect();
    Features::parse(&json!({
        "schema": 2, "revision": 1, "mapRevealed": true, "mapIdleEntry": false,
        "places": {}, "activities": false, "worldEvents": false, "systems": systems,
        "bodyPoses": true, "bodyPoseClips": false
    }))
    .unwrap()
}

/// Every key system on.
fn all_on() -> Features {
    let on: Vec<(&str, bool)> = CONTROLS.iter().map(|(name, _)| (*name, true)).collect();
    features(&on)
}

#[test]
fn each_key_switch_disables_its_own_action() {
    assert_eq!(controls::disabled(&all_on()).count(), 0);
    assert!(controls::calls(&all_on()).is_empty());
    for (name, action) in CONTROLS {
        let mut switches: Vec<(&str, bool)> =
            CONTROLS.iter().map(|(name, _)| (*name, true)).collect();
        switches.retain(|(other, _)| *other != name);
        switches.push((name, false));
        let off = features(&switches);
        assert_eq!(
            controls::disabled(&off).collect::<Vec<_>>(),
            [action],
            "{name}"
        );
        assert_eq!(controls::off(&off), [name]);
    }
    // The actions are the game's: the joaat hash of each action's name.
    assert_eq!(PHONE, 0x4CF8_71D0);
    assert_eq!(WEAPON_WHEEL, 0xAC4B_D4F1);
    // Every key system is one of the session's game systems.
    for (name, _) in CONTROLS {
        assert!(SYSTEMS.iter().any(|(known, _)| *known == name), "{name}");
    }
}

#[test]
fn the_defaults_disable_only_the_character_wheel() {
    let defaults = features(&[]);
    assert_eq!(
        controls::disabled(&defaults).collect::<Vec<_>>(),
        [controls::CHARACTER_WHEEL]
    );
}

#[test]
fn the_frame_runs_one_disable_per_key_that_is_off() {
    let off = features(&[("phone", false), ("weapon_wheel", false)]);
    let calls = controls::calls(&off);
    let named: Vec<(&str, Vec<Value>)> = calls
        .iter()
        .map(|(native, args)| (native.name(), args.clone()))
        .collect();
    // In the table's order; the character wheel is off by default.
    let disable = |action: u32| {
        (
            "DISABLE_CONTROL_ACTION",
            vec![json!(0), json!(action), json!(true)],
        )
    };
    assert_eq!(
        named,
        [
            disable(PHONE),
            disable(WEAPON_WHEEL),
            disable(controls::CHARACTER_WHEEL)
        ]
    );
    assert_eq!(
        controls::line(&["phone"]),
        "systems: keys disabled: phone; keys left to the game: phone_camera, weapon_wheel, \
         character_wheel, emote_wheel"
    );
}

#[test]
fn a_law_switch_is_told_on_a_change_again_while_off_and_given_back_once() {
    let now = Instant::now();
    // Never told: on is the game's own, left alone; off is told.
    assert!(!law::due(None, true, now));
    assert!(law::due(None, false, now));
    // Off: told again at the pace, not every frame.
    let told_off = Some((false, now));
    assert!(!law::due(told_off, false, now + Duration::from_millis(500)));
    assert!(law::due(told_off, false, now + LAW_EVERY));
    // Turned on: told once, then left alone.
    assert!(law::due(told_off, true, now));
    let told_on = Some((true, now));
    assert!(!law::due(told_on, true, now + LAW_EVERY * 10));
    // Off again.
    assert!(law::due(told_on, false, now));
}

#[test]
fn the_law_natives_are_the_opposite_ways_of_one_switch() {
    let names = |law: Law, on: bool| -> Vec<(&str, Vec<Value>)> {
        law::calls(law, on)
            .into_iter()
            .map(|(native, args)| (native.name(), args))
            .collect()
    };
    assert_eq!(
        names(Law::PoliceIncidents, false),
        [
            ("_SET_FORCE_SUPPRESS_INCIDENTS", vec![json!(true)]),
            ("_SET_INVESTIGATIONS_SUPPRESSED", vec![json!(true)]),
            ("SET_CREATE_RANDOM_COPS", vec![json!(false)]),
        ]
    );
    assert_eq!(
        names(Law::PoliceIncidents, true),
        [
            ("_SET_FORCE_SUPPRESS_INCIDENTS", vec![json!(false)]),
            ("_SET_INVESTIGATIONS_SUPPRESSED", vec![json!(false)]),
            ("SET_CREATE_RANDOM_COPS", vec![json!(true)]),
        ]
    );
    assert_eq!(
        names(Law::StuntJumps, false),
        [("SET_STUNT_JUMPS_CAN_TRIGGER", vec![json!(false)])]
    );
    for law in Law::ALL {
        assert!(SYSTEMS.iter().any(|(known, _)| *known == law.name()));
    }
}

#[test]
fn a_law_change_is_logged_once_and_the_proposed_names_are_noted_first() {
    let now = Instant::now();
    let first = law::line(Law::PoliceIncidents, false, None).unwrap();
    assert!(first.starts_with("systems: police_incidents off (") && first.contains("unchecked"));
    assert_eq!(
        law::line(Law::PoliceIncidents, true, Some((false, now))).as_deref(),
        Some("systems: police_incidents on")
    );
    assert_eq!(
        law::line(Law::StuntJumps, false, None).as_deref(),
        Some("systems: stunt_jumps off")
    );
    // Told again, unchanged: no line.
    assert_eq!(law::line(Law::StuntJumps, false, Some((false, now))), None);
}
