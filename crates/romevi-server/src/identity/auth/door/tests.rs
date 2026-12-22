// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use serde_json::json;

/// 2026-12-22 18:00 UTC, the tests' now.
const NOW: u64 = 1_797_962_400;
const DAY: u64 = 24 * 60 * 60;
/// How long an ordinary sign-in holds.
const LIFE: Duration = Duration::from_secs(DAY);
const HERE: &str = "this-server";

fn asks(level: Option<Level>) -> Asks {
    Asks {
        level,
        linux: false,
        server: Some(HERE.to_owned()),
    }
}

/// How a player whose ticket says `claims` gets in at a server that asks for `level`.
fn at(level: Level, claims: Value) -> Result<Entry, &'static str> {
    rule(&asks(Some(level)), Proof::of(&claims), None, NOW)
}

#[test]
fn a_server_that_asks_for_nothing_takes_everyone_and_sees_no_pass() {
    for claims in [
        json!({}),
        json!({ "guard": "unattested", "platform": "windows" }),
        json!({ "guard": "unattested", "guard_pass": NOW + DAY }),
        json!({ "guard": "unattested", "guard_pass": NOW - DAY }),
        json!({ "guard": "attested" }),
    ] {
        let entry = rule(&asks(None), Proof::of(&claims), None, NOW);
        assert_eq!(entry, Ok(Entry::Met), "{claims}");
    }
    assert_eq!(Door::asked(), None, "no server asks yet");
}

#[test]
fn each_level_takes_the_pcs_it_names() {
    use Level::{Standard, Strict};
    for (level, guard, comes_in) in [
        (Standard, "attested", true),
        (Standard, "attested-virtual", true),
        (Standard, "unattested", false),
        (Strict, "attested", true),
        (Strict, "attested-virtual", false),
        (Strict, "unattested", false),
        (Standard, "something new", false),
    ] {
        let entry = at(level, json!({ "guard": guard }));
        assert_eq!(entry.is_ok(), comes_in, "{guard} at {}", level.word());
    }
    assert_eq!(at(Standard, json!({})), Err(UNPROVEN));
}

#[test]
fn a_pass_lets_an_unproven_pc_in_until_its_time_and_no_longer() {
    for level in [Level::Standard, Level::Strict] {
        let with = |pass: Value| at(level, json!({ "guard": "unattested", "guard_pass": pass }));
        assert_eq!(with(json!(NOW + 1)), Ok(Entry::Pass(NOW + 1)));
        assert_eq!(with(json!(NOW)), Err(UNPROVEN), "over this second");
        assert_eq!(with(json!(NOW - DAY)), Err(UNPROVEN));
        // What is no time says nothing.
        for malformed in [
            json!("1797962401"),
            json!(-1),
            json!(1.5e12),
            json!(true),
            json!(null),
            json!([NOW + DAY]),
        ] {
            assert_eq!(with(malformed.clone()), Err(UNPROVEN), "{malformed}");
        }
    }
}

#[test]
fn a_pass_stands_beside_a_plain_no_only() {
    let pass = NOW + DAY;
    let alone = json!({ "guard_pass": pass });
    assert_eq!(at(Level::Standard, alone), Err(UNPROVEN));
    // A virtual PC where none is taken is known for what it is.
    let cloud = json!({ "guard": "attested-virtual", "guard_pass": pass });
    assert_eq!(at(Level::Strict, cloud), Err(UNPROVEN));
    let linux = json!({ "guard": "unattested", "platform": "linux", "guard_pass": pass });
    assert_eq!(at(Level::Standard, linux), Err(LINUX));
}

#[test]
fn linux_comes_in_only_where_it_may() {
    let linux = Proof::of(&json!({ "guard": "unattested", "platform": "linux" }));
    let mut asks = asks(Some(Level::Standard));
    assert_eq!(rule(&asks, linux, None, NOW), Err(LINUX));
    asks.linux = true;
    assert_eq!(rule(&asks, linux, None, NOW), Ok(Entry::Met));
    let windows = Proof::of(&json!({ "guard": "unattested", "platform": "windows" }));
    assert_eq!(rule(&asks, windows, None, NOW), Err(UNPROVEN));
}

#[test]
fn a_test_comes_in_only_on_the_server_its_ticket_names() {
    let asks = asks(Some(Level::Strict));
    let own_build = Proof::of(&json!({ "guard": "unattested" }));
    let on = |server| rule(&asks, own_build, server, NOW);
    assert_eq!(on(Some(HERE)), Ok(Entry::Test));
    assert_eq!(on(Some("another")), Err(UNPROVEN));
    let nameless = Asks {
        server: None,
        ..asks.clone()
    };
    assert_eq!(rule(&nameless, own_build, None, NOW), Err(UNPROVEN));
}

/// A door that asks for a proven PC, and a player whose ticket says `claims`.
fn door() -> Door {
    let door = Door::default();
    *door.asks.write().unwrap() = asks(Some(Level::Standard));
    door
}

fn account(claims: Value) -> Account {
    Account {
        id: "a1".into(),
        name: "One".into(),
        proved: None,
        test_on: None,
        proof: Proof::of(&claims),
    }
}

#[test]
fn a_sign_in_with_a_pass_ends_with_it_and_the_console_says_who_has_one() {
    let door = door();
    let ends = NOW + DAY;
    let until = NOW + DAY / 2;
    let passing = account(json!({ "guard": "unattested", "guard_pass": until }));
    assert_eq!(door.admit(&passing, NOW, LIFE), Ok(until));
    let here = ["a1".to_owned()];
    let lines = door.lines(&here);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("a proven PC (standard)"));
    assert!(lines[1].contains("a1") && lines[1].contains("2026-12-23 06:00 UTC"));
    assert_eq!(door.lines(&[]).len(), 1, "they are not here");
    // A long pass makes no sign-in longer.
    let long = account(json!({ "guard": "unattested", "guard_pass": NOW + 7 * DAY }));
    assert_eq!(door.admit(&long, NOW, LIFE), Ok(ends));
    // Proven since: an ordinary player.
    let proven = account(json!({ "guard": "attested" }));
    assert_eq!(door.admit(&proven, NOW, LIFE), Ok(ends));
    assert_eq!(door.lines(&here).len(), 1);
}

#[test]
fn a_pass_that_ran_out_is_forgotten_and_its_player_not_let_in() {
    let door = door();
    let until = NOW + DAY;
    let passing = account(json!({ "guard": "unattested", "guard_pass": until }));
    assert_eq!(door.admit(&passing, NOW, LIFE), Ok(until));
    assert_eq!(door.admit(&passing, until, LIFE), Err(UNPROVEN));
    assert_eq!(door.lines(&["a1".to_owned()]).len(), 1);
}

#[test]
fn a_door_that_asks_for_nothing_says_so() {
    let door = Door::default();
    let unproven = account(json!({ "guard": "unattested", "guard_pass": NOW + 1 }));
    assert_eq!(door.admit(&unproven, NOW, LIFE), Ok(NOW + DAY));
    let lines = door.lines(&["a1".to_owned()]);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("no proof"));
}
