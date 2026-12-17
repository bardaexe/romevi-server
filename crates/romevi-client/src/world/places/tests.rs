// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_game::holds::Holder;
use romevi_game::map::{Applied, Patch};
use romevi_session::features::Features;
use serde_json::{Value, json};

use super::fog::{
    FOG_EVERY, IS_REVEALED, Progress, REVEAL, Reveal, Step, Walk, fog_due, reveal_step,
    revealed_line, walk,
};
use super::grid;
use super::holds::{
    ATMS, Decision, Found, Holding, REAL_ESTATE, SHOP_TYPES, SHOPS, decide, held_line,
};
use super::tick::{Done, describe, entry_line, wanted_entry};

fn features(revealed: bool, idle: bool) -> Features {
    Features::parse(&json!({
        "schema": 1, "revision": 1, "mapRevealed": revealed, "mapIdleEntry": idle,
        "places": {"gun_shops": true, "real_estate": false, "banks": true},
        "activities": false, "worldEvents": false,
        "bodyPoses": true, "bodyPoseClips": false
    }))
    .unwrap()
}

fn done(fog: Option<bool>, fog_at: Option<Instant>) -> Done {
    Done {
        fog,
        fog_at,
        checked_at: None,
        entry: None,
        reveal: Reveal::Due,
        opened: false,
        passes: 0,
    }
}

#[test]
fn the_fog_is_set_on_a_change_and_kept_while_revealed() {
    let now = Instant::now();
    // Never touched: revealed hides it; not revealed leaves the game's own.
    assert_eq!(fog_due(&done(None, None), true, now), Some(true));
    assert_eq!(fog_due(&done(None, None), false, now), None);
    // Hidden: set again only every few seconds.
    let hidden = done(Some(true), Some(now));
    assert_eq!(fog_due(&hidden, true, now + Duration::from_secs(1)), None);
    assert_eq!(fog_due(&hidden, true, now + FOG_EVERY), Some(true));
    // Turned off: given back once, then left alone.
    assert_eq!(fog_due(&hidden, false, now), Some(false));
    let back = done(Some(false), Some(now));
    assert_eq!(fog_due(&back, false, now + FOG_EVERY * 10), None);
    // Turned on again.
    assert_eq!(fog_due(&back, true, now), Some(true));
}

#[test]
fn the_grid_covers_the_world_in_bounds() {
    assert_eq!(grid::columns(), 121);
    assert_eq!(grid::rows(), 154);
    assert_eq!(grid::points(), 121 * 154);
    assert_eq!(grid::point(0), Some((-12_000.0, -11_000.0)));
    assert_eq!(grid::point(1), Some((-11_850.0, -11_000.0)));
    assert_eq!(grid::point(grid::columns()), Some((-12_000.0, -10_850.0)));
    assert_eq!(grid::point(grid::points()), None);
    let (mut low_x, mut high_x, mut low_y, mut high_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for index in 0..grid::points() {
        let (x, y) = grid::point(index).unwrap();
        low_x = low_x.min(x);
        high_x = high_x.max(x);
        low_y = low_y.min(y);
        high_y = high_y.max(y);
    }
    // Within the bounds, and past the points the game's own scripts use on every side.
    assert!(low_x >= grid::X_FROM as f32 && high_x <= grid::X_TO as f32);
    assert!(low_y >= grid::Y_FROM as f32 && high_y <= grid::Y_TO as f32);
    assert!(low_x < -9_700.0 && high_x > 2_800.0 && low_y < -8_300.0 && high_y > 9_000.0);
    // A pass takes some two seconds of frames, not one long frame.
    assert!(grid::points().div_ceil(grid::PER_FRAME) > 60);
}

#[test]
fn the_pass_starts_once_and_restarts_on_a_setting_change() {
    // Free roam with the map revealed: starts, goes on, then nothing more.
    assert_eq!(reveal_step(Reveal::Due, false, true), Step::Start);
    let walking = Reveal::Walking(Walk::default());
    assert_eq!(reveal_step(walking, true, true), Step::Continue);
    assert_eq!(reveal_step(Reveal::Walked, true, true), Step::Nothing);
    assert_eq!(reveal_step(Reveal::Stopped, true, true), Step::Nothing);
    // Turned off after this game opened the fog: reset once (the pass is due again then and
    // nothing is opened), also half-way through a pass.
    assert_eq!(reveal_step(Reveal::Walked, true, false), Step::Reset);
    assert_eq!(reveal_step(walking, true, false), Step::Reset);
    assert_eq!(reveal_step(Reveal::Due, false, false), Step::Nothing);
    // Never revealed by this game: the game's own fog, left alone.
    assert_eq!(reveal_step(Reveal::Stopped, false, false), Step::Nothing);
    // Turned on again: due again, so it starts.
    assert_eq!(reveal_step(Reveal::Due, false, true), Step::Start);
}

#[test]
fn the_pass_resumes_across_frames_and_opens_only_what_is_fogged() {
    // Fogged west of x = 0; a reveal opens the point.
    let opened = std::cell::RefCell::new(Vec::<(f32, f32)>::new());
    let is_revealed = |x: f32, y: f32| Some(x >= 0.0 || opened.borrow().contains(&(x, y)));
    let open = |x: f32, y: f32| {
        opened.borrow_mut().push((x, y));
        true
    };
    let mut state = Walk::default();
    assert_eq!(walk(&mut state, 10, is_revealed, open), Progress::More);
    assert_eq!((state.next, state.checked, state.opened), (10, 10, 10));
    let mut frames = 1;
    while walk(&mut state, grid::PER_FRAME, is_revealed, open) == Progress::More {
        frames += 1;
    }
    assert!(frames > 60);
    assert_eq!(state.next, grid::points());
    assert_eq!(state.checked as usize, grid::points());
    let west = (0..grid::points())
        .filter(|&i| grid::point(i).unwrap().0 < 0.0)
        .count();
    assert_eq!(state.opened as usize, west);
    assert_eq!(state.stayed, 0);
    // Done: another slice does nothing.
    assert_eq!(
        walk(&mut state, 10, |_, _| unreachable!(), |_, _| unreachable!()),
        Progress::Finished
    );
}

#[test]
fn a_failing_native_stops_the_pass_and_a_reveal_that_does_not_take_is_counted() {
    let mut state = Walk::default();
    assert_eq!(
        walk(&mut state, 10, |_, _| None, |_, _| true),
        Progress::Failed(IS_REVEALED)
    );
    assert_eq!(state.next, 0);
    let mut state = Walk::default();
    assert_eq!(
        walk(&mut state, 10, |_, _| Some(false), |_, _| false),
        Progress::Failed(REVEAL)
    );
    // The reveal runs but the point stays fogged.
    let mut state = Walk::default();
    assert_eq!(
        walk(&mut state, 5, |_, _| Some(false), |_, _| true),
        Progress::More
    );
    assert_eq!((state.opened, state.stayed), (5, 5));
    let (line, warn) = revealed_line(&state, false);
    assert!(warn && line.contains("5 regions opened") && line.contains("still read as fogged"));
    // Nothing fogged on the first pass: a warning; on a later pass, news.
    let none = Walk {
        next: 10,
        checked: 10,
        opened: 0,
        stayed: 0,
    };
    let (line, warn) = revealed_line(&none, true);
    assert!(warn && line.starts_with("map: fog of war revealed (0 regions opened, 10 points"));
    assert!(!revealed_line(&none, false).1);
    let good = Walk { opened: 40, ..none };
    assert_eq!(
        revealed_line(&good, true),
        (
            "map: fog of war revealed (40 regions opened, 10 points checked)".to_owned(),
            false
        )
    );
}

fn places(on: &[&str]) -> Features {
    let places: serde_json::Map<String, Value> = on
        .iter()
        .map(|name| ((*name).to_owned(), json!(true)))
        .collect();
    Features::parse(&json!({
        "schema": 1, "revision": 1, "mapRevealed": true, "mapIdleEntry": false,
        "places": places, "activities": false, "worldEvents": false,
        "bodyPoses": true, "bodyPoseClips": false
    }))
    .unwrap()
}

#[test]
fn each_category_is_released_unless_its_switch_is_off() {
    let all = places(&["atms", "real_estate", "gun_shops", "banks"]);
    for hash in [ATMS, REAL_ESTATE, SHOPS, 0x255E_422A, 0x9E20_C73C] {
        assert_eq!(decide(hash, &all), Decision::Release, "{hash:08X}");
    }
    let none = places(&[]);
    assert_eq!(decide(ATMS, &none), Decision::Keep("atms off"));
    assert_eq!(
        decide(REAL_ESTATE, &none),
        Decision::Keep("real_estate off")
    );
    assert_eq!(
        decide(SHOPS, &none),
        Decision::Keep("every shop switch off")
    );
    // Categories with no switch of their own are always released.
    assert_eq!(decide(0x255E_422A, &none), Decision::Release);
    assert_eq!(decide(0x84ED_18E1, &none), Decision::Release);
    // Any one shop type releases the game's shop category.
    for shop in SHOP_TYPES {
        assert_eq!(decide(SHOPS, &places(&[shop])), Decision::Release, "{shop}");
    }
    assert_eq!(
        decide(SHOPS, &places(&["banks", "atms"])),
        Decision::Keep("every shop switch off")
    );
    // Server defaults: real estate kept, the rest released.
    let defaults = features(true, false);
    assert_eq!(
        decide(REAL_ESTATE, &defaults),
        Decision::Keep("real_estate off")
    );
    assert_eq!(decide(SHOPS, &defaults), Decision::Release);
}

#[test]
fn the_held_line_names_each_hold_and_its_thread() {
    let found = Found {
        holders: vec![
            Holder {
                thread: 12,
                category: ATMS,
            },
            Holder {
                thread: 12,
                category: REAL_ESTATE,
            },
            Holder {
                thread: 99,
                category: 0x255E_422A,
            },
        ],
        held: vec![ATMS, REAL_ESTATE, 0x255E_422A, 0xC8D9_5C91],
    };
    let line = held_line(
        &found,
        |holder| {
            if holder.thread == 12 {
                Holding::Alive(0x5B5E_EFFE)
            } else {
                Holding::Gone
            }
        },
        |category| decide(category, &places(&["atms"])),
    );
    assert_eq!(
        line,
        "places: held by the story: atms (1C7A8485) by thread 12 (5B5EEFFE), realestate \
         (8A6A62BF) by thread 12 (5B5EEFFE, kept: real_estate off), 255E422A by thread 99 \
         (gone); held with no holder entry: C8D95C91"
    );
    let nothing = Found {
        holders: Vec::new(),
        held: Vec::new(),
    };
    assert_eq!(
        held_line(&nothing, |_| Holding::Gone, |_| Decision::Release),
        "places: nothing held"
    );
}

#[test]
fn the_idle_entry_follows_the_setting() {
    assert_eq!(wanted_entry(&features(true, false)), Patch::Removed);
    assert_eq!(wanted_entry(&features(true, true)), Patch::Game);
}

#[test]
fn the_log_line_names_every_switch() {
    let line = describe(&features(true, false));
    assert!(line.contains("map_revealed on"), "{line}");
    assert!(line.contains("map_idle_entry off"), "{line}");
    assert!(line.contains("places on: banks, gun_shops"), "{line}");
    assert!(line.contains("places off: real_estate"), "{line}");
    assert!(line.contains("activities off") && line.contains("world_events off"));
    let lines = [
        entry_line(Applied::Changed(Patch::Removed)),
        entry_line(Applied::Already(Patch::Game)),
        entry_line(Applied::Missing(romevi_game::map::Missing::NotLoaded)),
        entry_line(Applied::Unexpected([0xAB; romevi_game::map::WINDOW])),
        entry_line(Applied::ReadOnly),
    ];
    assert!(lines[0].contains("removed"));
    assert!(lines[1].contains("game's own"));
    assert!(lines[2].contains("waits"));
    assert!(lines[3].contains("NOT changed") && lines[3].contains("ABAB"));
    assert!(lines[4].contains("NOT changed"));
}
