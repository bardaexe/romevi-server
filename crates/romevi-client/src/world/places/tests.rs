// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_game::holds::Holder;
use romevi_game::map::{Applied, Patch};
use romevi_session::features::Features;
use serde_json::{Value, json};

use super::categories::{
    ACTIVITY_LOCATION, ACTIVITY_LOCATIONS, ATMS, BASKETBALL, COLLECTIBLES, Decision, GOVERNED,
    LISTED_MEANS, Listed, PHOTO_OPS, PLAYER_VEHICLES, REAL_ESTATE, RENTALS, SHOP_TYPES, SHOPS,
    STUNTS, decide, decide_as, kept, kept_as,
};
use super::fog::{
    FOG_EVERY, IS_REVEALED, Progress, REVEAL, Reveal, Step, Walk, fog_due, reveal_step,
    revealed_line, walk,
};
use super::grid;
use super::holds::{Found, Holding, held_line};
use super::own::{Change, Own, changes, line, set_aside};
use super::tick::{Done, WANTED_ENTRY, describe, entry_line};

fn features(revealed: bool) -> Features {
    Features::parse(&json!({
        "schema": 2, "revision": 1, "mapRevealed": revealed,
        "places": {"gun_shops": true, "real_estate": false, "banks": true},
        "activities": false, "worldEvents": false, "systems": {}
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
        "schema": 2, "revision": 1, "mapRevealed": true,
        "places": places, "activities": false, "worldEvents": false, "systems": {}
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
    // Categories with no switch of their own are always released; the stunt jumps' follow a
    // game system, on by default.
    assert_eq!(decide(0x255E_422A, &none), Decision::Release);
    assert_eq!(decide(STUNTS, &none), Decision::Release);
    // Any one shop type releases the game's shop category.
    for shop in SHOP_TYPES {
        assert_eq!(decide(SHOPS, &places(&[shop])), Decision::Release, "{shop}");
    }
    assert_eq!(
        decide(SHOPS, &places(&["banks", "atms"])),
        Decision::Keep("every shop switch off")
    );
    // Server defaults: real estate kept, the rest released.
    let defaults = features(true);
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
fn the_idle_entry_is_always_removed() {
    assert_eq!(WANTED_ENTRY, Patch::Removed);
}

#[test]
fn the_log_line_names_every_switch() {
    let line = describe(&features(true));
    assert!(line.contains("map_revealed on"), "{line}");
    assert!(!line.contains("map_idle_entry"), "{line}");
    assert!(line.contains("places on: banks, gun_shops"), "{line}");
    assert!(line.contains("places off: real_estate"), "{line}");
    assert!(line.contains("activities off") && line.contains("world_events off"));
    // The defaults turn only these off.
    assert!(
        line.ends_with(
            "systems off: police, robberies, combat_roll, reduced_vehicle_damage, story_door_locks"
        ),
        "{line}"
    );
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

/// The server's features with `systems` named and activities as given (no place type on).
fn systems(activities: bool, systems: &[(&str, bool)]) -> Features {
    let systems: serde_json::Map<String, Value> = systems
        .iter()
        .map(|(name, on)| ((*name).to_owned(), json!(on)))
        .collect();
    Features::parse(&json!({
        "schema": 2, "revision": 1, "mapRevealed": true,
        "places": {}, "activities": activities, "worldEvents": false, "systems": systems
    }))
    .unwrap()
}

#[test]
fn every_governed_category_follows_its_switches() {
    // Each category once, each with a switch and a reason.
    for (index, governed) in GOVERNED.iter().enumerate() {
        assert!(!governed.switches.is_empty() && !governed.off.is_empty());
        assert!(
            GOVERNED[index + 1..]
                .iter()
                .all(|other| other.category != governed.category)
        );
    }
    // The activities govern their locations and the basketball courts.
    let on = systems(true, &[]);
    let off = systems(false, &[]);
    for hash in [ACTIVITY_LOCATIONS, ACTIVITY_LOCATION, BASKETBALL] {
        assert_eq!(decide(hash, &on), Decision::Release, "{hash:08X}");
        assert_eq!(
            decide(hash, &off),
            Decision::Keep("activities off"),
            "{hash:08X}"
        );
    }
    // Collectibles, stunt jumps and photo ops follow their game systems.
    let all_off = systems(
        true,
        &[
            ("collectibles", false),
            ("stunt_jumps", false),
            ("photo_ops", false),
            ("personal_vehicles", false),
        ],
    );
    assert_eq!(
        decide(COLLECTIBLES, &all_off),
        Decision::Keep("collectibles off")
    );
    assert_eq!(decide(STUNTS, &all_off), Decision::Keep("stunt_jumps off"));
    assert_eq!(decide(PHOTO_OPS, &all_off), Decision::Keep("photo_ops off"));
    assert_eq!(decide(COLLECTIBLES, &on), Decision::Release);
    // The rentals follow their game system.
    let rentals_off = systems(true, &[("rentals", false)]);
    assert_eq!(decide(RENTALS, &rentals_off), Decision::Keep("rentals off"));
    assert_eq!(decide(RENTALS, &on), Decision::Release);
    assert!(kept(&rentals_off).contains(&RENTALS) && !kept(&on).contains(&RENTALS));
    assert_eq!(
        decide(PLAYER_VEHICLES, &all_off),
        Decision::Keep("personal_vehicles off")
    );
    assert_eq!(decide(PLAYER_VEHICLES, &on), Decision::Release);
    // The five unnamed ones are never held by the framework.
    for unnamed in [
        0x255E_422A,
        0xC8D9_5C91,
        0x676E_B230,
        0x47D1_9306,
        0xD52D_0355,
    ] {
        assert_eq!(decide(unnamed, &off), Decision::Release, "{unnamed:08X}");
        assert!(!kept(&off).contains(&unnamed));
    }
    // With nothing on, the framework holds every governed category.
    assert_eq!(kept(&all_off).len(), GOVERNED.len() - 4);
    let nothing = systems(
        false,
        &[
            ("collectibles", false),
            ("stunt_jumps", false),
            ("photo_ops", false),
            ("rentals", false),
            ("personal_vehicles", false),
        ],
    );
    assert_eq!(kept(&nothing).len(), GOVERNED.len());
    // Cash machines not named (off), real estate off, the activities off.
    let defaults = features(true);
    assert_eq!(
        kept(&defaults),
        [
            ATMS,
            REAL_ESTATE,
            ACTIVITY_LOCATIONS,
            ACTIVITY_LOCATION,
            BASKETBALL
        ]
    );
}

#[test]
fn the_framework_holds_once_releases_once_and_holds_again_when_its_entry_is_gone() {
    let wanted = [ATMS, SHOPS];
    // Nothing held yet: both held.
    assert_eq!(
        changes(&wanted, &Own::new(), None),
        [Change::Hold(ATMS), Change::Hold(SHOPS)]
    );
    // Held at read 3: not again while present, nor before a later read saw it.
    let own: Own = [(ATMS, 3), (SHOPS, 3)].into();
    assert!(changes(&wanted, &own, None).is_empty());
    assert!(changes(&wanted, &own, Some((3, &[]))).is_empty());
    assert!(changes(&wanted, &own, Some((4, &[ATMS, SHOPS]))).is_empty());
    // A later read without the framework's entry for one: held again.
    assert_eq!(
        changes(&wanted, &own, Some((4, &[SHOPS]))),
        [Change::HoldAgain(ATMS)]
    );
    // A switch on again: released once (it then leaves the own holds).
    assert_eq!(changes(&[SHOPS], &own, None), [Change::Release(ATMS)]);
    let after: Own = [(SHOPS, 3)].into();
    assert!(changes(&[SHOPS], &after, Some((5, &[SHOPS]))).is_empty());
    // The log names what was done and why.
    let off = places(&[]);
    assert_eq!(
        line(Change::Hold(ATMS), &off),
        "places: holding atms (1C7A8485) (own): atms off"
    );
    assert!(line(Change::HoldAgain(ATMS), &off).contains("was gone; held again"));
    assert_eq!(
        line(Change::Release(ATMS), &places(&["atms"])),
        "places: released atms (1C7A8485) (own): its switch is on"
    );
}

#[test]
fn the_framework_s_holds_are_set_aside_from_the_story_s() {
    let framework = 7;
    let mut holders = vec![
        Holder {
            thread: 12,
            category: ATMS,
        },
        Holder {
            thread: framework,
            category: ATMS,
        },
        Holder {
            thread: framework,
            category: REAL_ESTATE,
        },
    ];
    let mut held = vec![ATMS, REAL_ESTATE, 0xC8D9_5C91];
    let ours = set_aside(&mut holders, &mut held, framework);
    assert_eq!(ours, [ATMS, REAL_ESTATE]);
    assert_eq!(
        holders,
        [Holder {
            thread: 12,
            category: ATMS
        }]
    );
    // Real estate only the framework holds: not the story's. Cash machines the story holds too.
    assert_eq!(held, [ATMS, 0xC8D9_5C91]);
}

#[test]
fn until_the_game_shows_otherwise_a_listed_category_is_held() {
    assert_eq!(LISTED_MEANS, Listed::Held);
    let off = places(&[]);
    let on = places(&["atms"]);
    assert_eq!(decide(ATMS, &off), decide_as(Listed::Held, ATMS, &off));
    assert_eq!(decide(ATMS, &on), decide_as(Listed::Held, ATMS, &on));
    assert_eq!(kept(&off), kept_as(Listed::Held, &off));
}

#[test]
fn each_reading_of_a_listed_category_turns_the_switch_its_own_way() {
    // (meaning, atms on, the story's entry, the framework's own entry wanted)
    let table = [
        (Listed::Held, true, Decision::Release, false),
        (Listed::Held, false, Decision::Keep("atms off"), true),
        (
            Listed::Enabled,
            true,
            Decision::Keep("a switch of it is on"),
            true,
        ),
        (Listed::Enabled, false, Decision::Release, false),
    ];
    for (meaning, atms, story, own) in table {
        let features = if atms { places(&["atms"]) } else { places(&[]) };
        assert_eq!(
            decide_as(meaning, ATMS, &features),
            story,
            "{meaning:?}, atms {atms}"
        );
        assert_eq!(
            kept_as(meaning, &features).contains(&ATMS),
            own,
            "{meaning:?}, atms {atms}"
        );
        assert_eq!(meaning.listed_wanted(atms), own);
    }
}

#[test]
fn a_category_with_no_switch_is_released_only_when_listed_means_held() {
    let off = places(&[]);
    for unnamed in [0x255E_422A, 0xC8D9_5C91] {
        assert_eq!(decide_as(Listed::Held, unnamed, &off), Decision::Release);
        assert_eq!(
            decide_as(Listed::Enabled, unnamed, &off),
            Decision::Keep("it has no switch")
        );
        assert!(!kept_as(Listed::Enabled, &off).contains(&unnamed));
    }
}

#[test]
fn when_listed_means_switched_on_every_governed_switch_turns_round() {
    let off = places(&[]);
    let shop = places(&["gun_shops"]);
    assert_eq!(decide_as(Listed::Enabled, SHOPS, &off), Decision::Release);
    assert_eq!(
        decide_as(Listed::Enabled, SHOPS, &shop),
        Decision::Keep("a switch of it is on")
    );
    assert!(kept_as(Listed::Enabled, &shop).contains(&SHOPS));
    assert!(!kept_as(Listed::Enabled, &off).contains(&SHOPS));
    // Every governed category is either the story's to keep or the framework's to list, never
    // both ways at once: the two readings want exactly opposite lists.
    for governed in &GOVERNED {
        for features in [&off, &shop] {
            let held = kept_as(Listed::Held, features).contains(&governed.category);
            let enabled = kept_as(Listed::Enabled, features).contains(&governed.category);
            assert_ne!(held, enabled, "{:08X}", governed.category);
        }
    }
}
