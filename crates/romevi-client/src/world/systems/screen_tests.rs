// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screens, the death look, the minimap and the doors: what each decides, without the game.

use std::time::{Duration, Instant};

use romevi_session::features::{Features, SYSTEMS};
use serde_json::{Value, json};

use super::screens::{SCREENS, Step, step};
use super::{SHOWN_SYSTEMS, doors, effects, minimap, screens, shown_values};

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

#[test]
fn the_defaults_show_the_screens() {
    let defaults = features(&[]);
    assert_eq!(shown_values(&defaults), [true; SHOWN_SYSTEMS.len()]);
    for system in SHOWN_SYSTEMS {
        assert!(
            SYSTEMS.iter().any(|(known, _)| *known == system),
            "{system}"
        );
    }
    for (system, _) in SCREENS {
        assert!(SHOWN_SYSTEMS.contains(&system));
    }
}

#[test]
fn a_screen_is_taken_off_while_off_and_given_back_once_on() {
    assert_eq!(step(true, 0), Step::Hide);
    assert_eq!(
        step(true, 2),
        Step::Hide,
        "a movie made later is taken off too"
    );
    assert_eq!(step(false, 2), Step::Show);
    assert_eq!(step(false, 0), Step::Nothing, "never touched while on");
}

#[test]
fn the_minimap_alone_is_off_while_the_camera_stands_over_the_sky() {
    let on = features(&[]);
    assert!(screens::off(Some(&on), "minimap", true));
    assert!(!screens::off(Some(&on), "game_hud", true));
    assert!(!screens::off(Some(&on), "minimap", false));
    assert!(!screens::off(None, "minimap", true), "given back");
    let without = features(&[("minimap", false)]);
    assert!(screens::off(Some(&without), "minimap", false));
}

#[test]
fn the_death_look_is_stopped_while_dead_and_shortly_after() {
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    assert!(effects::stopping(true, true, None, start));
    assert!(effects::stopping(true, false, Some(start), after(4)));
    assert!(!effects::stopping(true, false, Some(start), after(5)));
    assert!(
        !effects::stopping(false, true, Some(start), start),
        "on: the game's look"
    );
    assert!(
        !effects::stopping(true, false, None, start),
        "alive: nothing stopped"
    );
    assert_eq!(effects::listed(&[]), "none");
}

#[test]
fn the_minimap_override_is_told_again_while_kept_and_let_go_once() {
    let start = Instant::now();
    let soon = start + Duration::from_millis(500);
    let later = start + minimap::MINIMAP_EVERY;
    assert_eq!(minimap::due(None, true, start), Some(true));
    assert_eq!(
        minimap::due(None, false, start),
        None,
        "never told: the game's own"
    );
    assert_eq!(minimap::due(Some((true, start)), true, soon), None);
    assert_eq!(minimap::due(Some((true, start)), true, later), Some(true));
    assert_eq!(minimap::due(Some((true, start)), false, soon), Some(false));
    assert_eq!(
        minimap::due(Some((false, start)), false, later),
        None,
        "let go once"
    );
}

#[test]
fn the_doors_are_read_every_two_seconds() {
    let start = Instant::now();
    assert!(doors::due(None, start));
    assert!(!doors::due(Some(start), start + Duration::from_secs(1)));
    assert!(doors::due(Some(start), start + doors::DOOR_PASS_INTERVAL));
}

#[test]
fn a_door_is_asked_once_and_gets_its_lock_back_once() {
    let locked = |open: &[u64]| romevi_game::doors::Pass {
        open: open.to_vec(),
        ..Default::default()
    };
    let mut asked = doors::Asked::default();
    assert_eq!(asked.open(&locked(&[1, 2])), [1, 2]);
    assert!(
        asked.open(&locked(&[2])).is_empty(),
        "2 is held by the game"
    );
    assert_eq!(
        asked.open(&locked(&[1, 2])),
        [1],
        "1 opened, then was locked again"
    );
    assert_eq!(
        asked.give_back(|door| door == 2),
        [2],
        "the server locks it now"
    );
    assert!(
        asked.any(),
        "a door this game opened is still without its lock"
    );
    assert_eq!(asked.give_back(|_| true), [1]);
    assert!(asked.give_back(|_| true).is_empty());
    assert!(
        !asked.any(),
        "every lock is back: a server switch may go on"
    );
}

#[test]
fn hundreds_of_doors_are_spread_over_passes() {
    let pass = romevi_game::doors::Pass {
        open: (0..100).collect(),
        ..Default::default()
    };
    let mut asked = doors::Asked::default();
    assert_eq!(asked.open(&pass).len(), doors::DOORS_PER_PASS);
    assert_eq!(asked.open(&pass).len(), 100 - doors::DOORS_PER_PASS);
}
