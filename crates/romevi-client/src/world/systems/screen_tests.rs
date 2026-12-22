// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screens, the death look, the minimap and the doors: what each decides, without the game.

use std::time::{Duration, Instant};

use romevi_session::features::{Features, SYSTEMS};
use serde_json::{Value, json};

use super::screens::{SCREENS, Step, step};
use super::{CENSUS_SYSTEMS, census_values, doors, effects, minimap};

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
fn the_defaults_show_the_screens_and_take_the_story_s_doors_and_death_look_off() {
    let defaults = features(&[]);
    assert_eq!(census_values(&defaults), [true, true, false, false, false]);
    for system in CENSUS_SYSTEMS {
        assert!(
            SYSTEMS.iter().any(|(known, _)| *known == system),
            "{system}"
        );
    }
    for (system, _) in SCREENS {
        assert!(CENSUS_SYSTEMS.contains(&system));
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
fn the_doors_are_walked_every_two_seconds_while_off() {
    let start = Instant::now();
    assert!(doors::due(true, None, start));
    assert!(!doors::due(
        true,
        Some(start),
        start + Duration::from_secs(1)
    ));
    assert!(doors::due(
        true,
        Some(start),
        start + doors::DOOR_PASS_INTERVAL
    ));
    assert!(
        !doors::due(false, None, start),
        "on: the story's locks stay"
    );
}
