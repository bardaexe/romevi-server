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
        "schema": 2, "revision": 1, "mapRevealed": true,
        "places": {}, "activities": false, "worldEvents": false, "systems": systems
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
    // Every switch on: only the keys always off are disabled.
    let always: Vec<u32> = CONTROLS
        .iter()
        .filter(|(name, _)| controls::ALWAYS_OFF.contains(name))
        .map(|(_, action)| *action)
        .collect();
    assert_eq!(controls::disabled(&all_on()).collect::<Vec<_>>(), always);
    assert_eq!(controls::calls(&all_on()).len(), always.len());
    let switched = CONTROLS
        .iter()
        .filter(|(name, _)| !controls::ALWAYS_OFF.contains(name));
    for (name, action) in switched {
        let mut switches: Vec<(&str, bool)> =
            CONTROLS.iter().map(|(name, _)| (*name, true)).collect();
        switches.retain(|(other, _)| other != name);
        switches.push((*name, false));
        let off = features(&switches);
        let mut disabled: Vec<u32> = controls::disabled(&off).collect();
        disabled.retain(|disabled| !always.contains(disabled));
        assert_eq!(disabled, [*action], "{name}");
        assert!(controls::off(&off).contains(name), "{name}");
    }
    // The actions are the game's: the joaat hash of each action's name.
    assert_eq!(PHONE, 0x4CF8_71D0);
    assert_eq!(WEAPON_WHEEL, 0xAC4B_D4F1);
    // Every key but the ones always off is one of the session's game systems; those are not.
    for (name, _) in CONTROLS {
        let system = SYSTEMS.iter().any(|(known, _)| *known == name);
        assert_eq!(system, !controls::ALWAYS_OFF.contains(&name), "{name}");
    }
}

#[test]
fn the_defaults_disable_only_the_character_wheel() {
    let defaults = features(&[]);
    assert_eq!(
        controls::disabled(&defaults).collect::<Vec<_>>(),
        [controls::CHARACTER_SWITCH]
    );
}

#[test]
fn the_character_wheel_stays_disabled_whatever_the_server_names() {
    let named = features(&[("character_wheel", true)]);
    assert_eq!(
        controls::disabled(&named).collect::<Vec<_>>(),
        [controls::CHARACTER_SWITCH]
    );
    assert_eq!(controls::off(&named), ["character_wheel"]);
}

#[test]
fn the_frame_runs_one_disable_per_key_that_is_off() {
    let off = features(&[("phone", false), ("weapon_wheel", false)]);
    let calls = controls::calls(&off);
    let named: Vec<(&str, Vec<Value>)> = calls
        .iter()
        .map(|(native, args)| (native.name(), args.clone()))
        .collect();
    // In the table's order; the character wheel is always off.
    let disable = |action: u32| {
        let related = action != controls::CHARACTER_SWITCH;
        (
            "DISABLE_CONTROL_ACTION",
            vec![json!(0), json!(action), json!(related)],
        )
    };
    assert_eq!(
        named,
        [
            disable(PHONE),
            disable(WEAPON_WHEEL),
            disable(controls::CHARACTER_SWITCH)
        ]
    );
    assert_eq!(
        controls::line(&controls::off(&off)),
        "systems: keys disabled: phone, weapon_wheel, character_wheel; keys left to the game: \
         phone_camera, emote_wheel"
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

#[test]
fn each_hud_element_follows_its_own_system() {
    use super::hud::{self, Outcome};
    use romevi_game::hud::{Element, Missing, State};
    // The defaults show everything but the focus bar, which no switch shows.
    for element in [Element::Cash, Element::Bank, Element::Stamina] {
        assert_eq!(hud::wanted(&features(&[]), element), State::Shown);
        let system = hud::system(element).unwrap();
        assert!(SYSTEMS.iter().any(|(known, _)| *known == system));
    }
    assert_eq!(hud::system(Element::Focus), None);
    assert_eq!(hud::wanted(&features(&[]), Element::Focus), State::Hidden);
    // Focus is no game system: no switch can name it.
    assert!(!SYSTEMS.iter().any(|(known, _)| *known == "focus"));
    let off = features(&[("money_hud", false)]);
    assert_eq!(hud::wanted(&off, Element::Cash), State::Hidden);
    assert_eq!(hud::wanted(&off, Element::Bank), State::Hidden);
    assert_eq!(hud::wanted(&off, Element::Stamina), State::Shown);
    let off = features(&[("stamina", false), ("focus", true)]);
    assert_eq!(hud::wanted(&off, Element::Stamina), State::Hidden);
    // A server that names focus anyway does not bring the bar back.
    assert_eq!(hud::wanted(&off, Element::Focus), State::Hidden);
    assert_eq!(hud::wanted(&off, Element::Cash), State::Shown);
    // Never touched and to be shown: not even read. Hidden once: checked from then on.
    assert!(!hud::due(State::Shown, None));
    assert!(hud::due(State::Hidden, None));
    assert!(hud::due(State::Shown, Some(Outcome::Done(State::Hidden))));
    assert_eq!(
        hud::line(Element::Cash, Outcome::Done(State::Hidden)),
        "systems: hud: cash hidden (money_hud off)"
    );
    assert_eq!(
        hud::line(Element::Focus, Outcome::Done(State::Hidden)),
        "systems: hud: focus bar hidden (on a server)"
    );
    assert_eq!(
        hud::line(Element::Stamina, Outcome::Done(State::Shown)),
        "systems: hud: stamina bar given back to the game (stamina on)"
    );
    assert!(
        hud::line(Element::Bank, Outcome::Missing(Missing::Manager))
            .starts_with("systems: hud: bank not reached yet: ")
    );
    assert!(hud::line(Element::Stamina, Outcome::Unexpected(7)).contains("count is 7"));
    assert_eq!(hud::HUD_EVERY, Duration::from_secs(1));
}

#[test]
fn the_vehicle_name_card_follows_its_own_system() {
    use super::hud::{self, Outcome};
    use romevi_game::hud::{Missing, State};
    assert!(
        SYSTEMS
            .iter()
            .any(|(known, on)| *known == hud::VEHICLE_NAME_SYSTEM && *on)
    );
    assert_eq!(hud::vehicle_name_wanted(&features(&[])), State::Shown);
    let off = features(&[(hud::VEHICLE_NAME_SYSTEM, false)]);
    assert_eq!(hud::vehicle_name_wanted(&off), State::Hidden);
    // Another HUD switch leaves it alone.
    let money_off = features(&[("money_hud", false), ("health_hud", false)]);
    assert_eq!(hud::vehicle_name_wanted(&money_off), State::Shown);
    // Never touched and to be shown: not even read; hidden: checked.
    assert!(!hud::due(hud::vehicle_name_wanted(&features(&[])), None));
    assert!(hud::due(hud::vehicle_name_wanted(&off), None));
    assert_eq!(
        hud::vehicle_name_line(Outcome::Done(State::Hidden)),
        "systems: hud: vehicle name card hidden (vehicle_name_hud off)"
    );
    assert_eq!(
        hud::vehicle_name_line(Outcome::Done(State::Shown)),
        "systems: hud: vehicle name card given back to the game (vehicle_name_hud on)"
    );
    assert!(
        hud::vehicle_name_line(Outcome::Missing(Missing::Rule))
            .starts_with("systems: hud: vehicle name card not reached yet: ")
    );
    assert!(hud::vehicle_name_line(Outcome::Unexpected(0)).contains("count is 0"));
}

#[test]
fn stamina_is_refilled_only_when_spent_and_readings_make_sense() {
    use super::body::refill;
    assert_eq!(refill(100.0, 40.0), Some(60.0));
    assert_eq!(refill(100.0, 100.0), None);
    assert_eq!(refill(100.0, 120.0), None);
    assert_eq!(refill(0.0, 0.0), None);
    assert_eq!(refill(f32::NAN, 1.0), None);
    assert_eq!(refill(100.0, -1.0), None);
    assert_eq!(refill(100.0, f32::INFINITY), None);
}

#[test]
fn what_was_changed_is_kept_per_character() {
    use super::body::{self, Changed};
    let ped = json!("000000000000000000000000000000A1");
    let other = json!("000000000000000000000000000000B2");
    let kept = Changed {
        ped: ped.clone(),
        drain: Some(1.0),
        disabled: [true, false],
        logged: Some(false),
        leaving: None,
    };
    // The same character keeps what was changed on it.
    assert_eq!(body::record_for(Some(kept.clone()), &ped), kept);
    // Another character starts as the game made it.
    let fresh = body::record_for(Some(kept), &other);
    assert_eq!(fresh.ped, other);
    assert_eq!(fresh.drain, None);
    assert_eq!(fresh.disabled, [false; body::ABILITY_SLOTS.len()]);
    assert_eq!(body::record_for(None, &ped).ped, ped);
    assert_eq!(
        body::line(false),
        "systems: stamina unlimited, its bar hidden; focus off on a server, its bar hidden"
    );
    assert_eq!(body::NO_DRAIN, 0.0);
}

/// Each car of the census is emptied once, a few at a census; cars gone from the census are
/// forgotten, and a new one is emptied.
#[test]
fn each_car_s_trunk_is_emptied_once_a_few_at_a_time() {
    use super::trunks::{MOST_AT_ONCE, fresh};
    let mut done = std::collections::BTreeSet::new();
    let census: Vec<u32> = (1..=40).collect();
    assert_eq!(fresh(&mut done, &census).len(), MOST_AT_ONCE);
    assert_eq!(fresh(&mut done, &census), (33..=40).collect::<Vec<_>>());
    assert!(fresh(&mut done, &census).is_empty(), "each car once");
    assert_eq!(fresh(&mut done, &[1, 41]), [41]);
    assert_eq!(done.len(), 2);
}

/// The new switches default to on: a game the server does not name them to leaves the rentals
/// and the trunks as the game has them.
#[test]
fn rentals_and_trunk_loot_are_on_unless_the_server_turns_them_off() {
    let unnamed = features(&[]);
    assert!(unnamed.system("rentals") && unnamed.system("trunk_loot"));
    let off = features(&[("rentals", false), ("trunk_loot", false)]);
    assert!(!off.system("rentals") && !off.system("trunk_loot"));
    assert!(
        SYSTEMS
            .iter()
            .any(|(name, on)| *name == "trunk_loot" && *on)
    );
}

#[test]
fn every_prompt_is_a_game_system_that_is_on_by_default() {
    use super::prompts::{PROMPTS, switch_argument};
    let mut seen = std::collections::BTreeSet::new();
    for (name, actions) in PROMPTS {
        assert!(SYSTEMS.contains(&(name, true)), "{name}");
        assert!(!actions.is_empty(), "{name}");
        for action in actions {
            assert_ne!(*action, 0, "{name}");
            assert!(
                seen.insert(*action),
                "{name}: {action:08X} is in two prompts"
            );
        }
    }
    // A server that names none leaves every prompt on, so nothing is ever switched.
    let defaults = features(&[]);
    assert!(PROMPTS.iter().all(|(name, _)| defaults.system(name)));
    assert_ne!(switch_argument(true), switch_argument(false));
}

#[test]
fn a_prompt_change_is_logged_once_and_the_unchecked_value_is_noted_first() {
    use super::prompts::line;
    let now = Instant::now();
    let first = line("trunk_prompt", false, None).unwrap();
    assert!(first.starts_with("systems: trunk_prompt off (") && first.contains("unchecked"));
    assert_eq!(
        line("trunk_prompt", true, Some((false, now))).as_deref(),
        Some("systems: trunk_prompt on")
    );
    assert_eq!(line("trunk_prompt", false, Some((false, now))), None);
}

#[test]
fn the_wasted_screen_is_hidden_only_while_dead_and_switched_off() {
    use super::wasted::{SYSTEM, hides};
    assert!(SYSTEMS.contains(&(SYSTEM, true)), "on by default");
    let off = features(&[(SYSTEM, false)]);
    let on = features(&[]);
    assert!(hides(&off, true));
    assert!(!hides(&off, false), "alive: the game's own HUD");
    assert!(
        !hides(&on, true),
        "dead, switch on: Wasted as the game draws it"
    );
    assert!(!hides(&on, false));
}

/// The tests that open unlocks, one at a time.
static UNLOCKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_unlock_kinds_follow_the_server_and_end_with_its_world() {
    use super::unlocks::{clear, describe, follow, kinds, received};
    use romevi_game::unlocks::open;
    use romevi_natives::unlocks::Kind;
    let _alone = UNLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    let every = Kind::ALL.iter().fold(0, |set, kind| set | kind.bit());
    // On unless the server says otherwise, each by its own name.
    assert_eq!(kinds(&features(&[])), every);
    for kind in Kind::ALL {
        let off = features(&[(kind.setting(), false)]);
        assert_eq!(kinds(&off), every & !kind.bit(), "{}", kind.setting());
    }
    // Nothing before the server's word, nothing outside its world.
    clear();
    assert!(!follow(true));
    received(Some(&features(&[("unlock_hair", false)])));
    assert_eq!((follow(false), open()), (false, 0));
    assert_eq!((follow(true), open()), (true, every & !Kind::Hair.bit()));
    assert!(!follow(true), "nothing changed");
    assert!(!describe(open()).contains("unlock_hair"));
    assert!(describe(open()).starts_with("unlocks: open: unlock_weapons, "));
    // Out of the world, then the session's end.
    assert_eq!((follow(false), open()), (true, 0));
    follow(true);
    clear();
    assert_eq!((open(), follow(true)), (0, false));
    assert!(describe(open()).starts_with("unlocks: none open"));
}

#[test]
fn the_probe_counts_what_the_game_and_the_server_unlocked() {
    use super::unlocks::{Counted, count};
    use romevi_game::unlocks::table::Entry;
    use romevi_natives::joaat;
    use romevi_natives::unlocks::Kind;
    let entry = |name: &str, flags: u8| Entry {
        id: joaat(name),
        flags,
    };
    let entries = [
        entry("weaponspec_shotgun_pumpaction_default", 0x84),
        entry("weaponspec_pistol_service_default", 0x02),
        entry("vehiclemod_rim_donk_001", 0x00),
        entry("unlock_bank_frozen", 0x00),
    ];
    let row = |in_table, by_the_game, answered| Counted {
        in_table,
        by_the_game,
        answered,
    };
    let rows = count(&entries, Kind::Weapons.bit());
    assert_eq!(rows[Kind::Weapons as usize], row(2, 1, 2));
    assert_eq!(rows[Kind::VehicleWheels as usize], row(1, 0, 0));
    assert_eq!(rows[Kind::ALL.len()], row(1, 0, 0), "of no kind");
    assert_eq!(rows[Kind::Tattoos as usize], Counted::default());
}

#[test]
fn a_body_is_closed_while_it_lies_there_and_opened_again() {
    use super::bodies::{BODY_LOOT, Mark, WEAPON_DROPS, mark};
    for system in [BODY_LOOT, WEAPON_DROPS] {
        assert!(SYSTEMS.contains(&(system, true)), "{system}: on by default");
    }
    let (off, on) = (true, false);
    // Down and not yet searched: closed, also again when the game opened it.
    assert_eq!(mark(off, true, false, false), Mark::Put);
    assert_eq!(mark(off, true, false, true), Mark::Put);
    // Searched already, by anyone: nothing to do, and never given back here.
    assert_eq!(mark(off, true, true, false), Mark::Leave);
    assert_eq!(mark(on, true, true, false), Mark::Leave);
    // Up again, or the system on again: only our own mark goes.
    assert_eq!(mark(off, false, true, true), Mark::TakeOff);
    assert_eq!(mark(on, true, true, true), Mark::TakeOff);
    // Someone who is up is never closed: they can be robbed.
    assert_eq!(mark(off, false, false, false), Mark::Leave);
}

/// The newest list of single items counts, in the server's world only.
#[test]
fn single_items_have_rules_of_their_own() {
    use super::unlocks::{clear, follow, orders};
    use romevi_game::unlocks::is_open;
    use romevi_session::Order;
    use romevi_session::order::{MAX_ITEM_UNLOCKS, Unlocks};
    let _alone = UNLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    clear();
    let order = |on: Vec<u32>| {
        Order::Unlocks(Unlocks {
            on,
            off: Vec::new(),
        })
    };
    orders(&[order(vec![5]), order(vec![9, 7])]);
    assert!(!is_open(7), "outside the world");
    follow(true);
    assert!(is_open(7) && is_open(9) && !is_open(5));
    // A list that is too long changes nothing.
    orders(&[order((0..=MAX_ITEM_UNLOCKS as u32).collect())]);
    assert!(is_open(7) && !is_open(5));
    clear();
    follow(true);
    assert!(!is_open(7));
}
