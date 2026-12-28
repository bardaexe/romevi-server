// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Player.OnSightGained` and `Player.OnSightLost` from the host: looked at only while a
//! resource listens, a baseline first, at most every `SIGHT_EVERY`, forgotten when nobody
//! listens. The world's sights are given by the test, on a clock it turns.

use super::Host;
use super::sight::Sights;
use crate::resources::tests::{Fixture, player, seen_named};
use crate::world::sight::SIGHT_EVERY;
use romevi_session::PlayerId;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// A resource that reports both hooks.
const LISTENS: &str = r#"
    Player.OnSightGained(function(viewer, target) seen('gained', viewer.Id, target.Id) end)
    Player.OnSightLost(function(viewer, target) seen('lost', viewer.Id, target.Id) end)
"#;

/// Who each player is shown, by plain ids.
fn sights(pairs: &[(u64, &[u64])]) -> Sights {
    pairs
        .iter()
        .map(|(viewer, targets)| {
            (
                PlayerId::new(*viewer),
                targets.iter().copied().map(PlayerId::new).collect(),
            )
        })
        .collect()
}

/// A host with `script` running as resource `sight` and players 1 and 2.
fn host(fixture: &Fixture, script: &str) -> Host {
    fixture.resource("sight", "scripts = ['server.lua']", script);
    let mut host = fixture.host(&["sight"]);
    host.players(vec![player(1), player(2)]);
    host.outgoing();
    seen_named(&mut host);
    host
}

/// One step at `now` with `given`: whether the world was read, and what the resource heard.
fn step(
    host: &mut Host,
    now: Instant,
    given: &Sights,
) -> (bool, Vec<(String, Vec<serde_json::Value>)>) {
    let read = Cell::new(false);
    host.sight_step(now, || {
        read.set(true);
        Some(given.clone())
    });
    host.outgoing();
    (read.get(), seen_named(host))
}

/// What a resource heard of one direction.
fn heard(hook: &str, viewer: u64, target: u64) -> (String, Vec<serde_json::Value>) {
    (hook.to_owned(), vec![viewer.into(), target.into()])
}

#[test]
fn nothing_is_looked_at_while_no_resource_listens() {
    let fixture = Fixture::new();
    let mut host = host(&fixture, "Player.OnLeft(function() end)");
    let (read, heard) = step(&mut host, Instant::now(), &sights(&[(1, &[2]), (2, &[])]));
    assert!(!read && heard.is_empty());
    assert!(host.sight.watch.is_none());
}

#[test]
fn the_first_look_is_a_baseline_and_the_next_tells_what_changed() {
    let fixture = Fixture::new();
    let mut host = host(&fixture, LISTENS);
    let start = Instant::now();
    let (read, told) = step(&mut host, start, &sights(&[(1, &[2]), (2, &[])]));
    assert!(read && told.is_empty());
    let (_, told) = step(
        &mut host,
        start + SIGHT_EVERY,
        &sights(&[(1, &[]), (2, &[1])]),
    );
    assert_eq!(told, [heard("lost", 1, 2), heard("gained", 2, 1)]);
}

#[test]
fn a_look_is_not_repeated_within_sight_every() {
    let fixture = Fixture::new();
    let mut host = host(&fixture, LISTENS);
    let start = Instant::now();
    step(&mut host, start, &sights(&[(1, &[]), (2, &[])]));
    let changed = sights(&[(1, &[2]), (2, &[])]);
    let soon = start + SIGHT_EVERY - Duration::from_millis(1);
    let (read, told) = step(&mut host, soon, &changed);
    assert!(!read && told.is_empty());
    let (read, told) = step(&mut host, start + SIGHT_EVERY, &changed);
    assert!(read);
    assert_eq!(told, [heard("gained", 1, 2)]);
}

#[test]
fn a_player_the_resources_do_not_know_is_not_told() {
    let fixture = Fixture::new();
    let mut host = host(&fixture, LISTENS);
    let start = Instant::now();
    step(&mut host, start, &sights(&[(1, &[]), (2, &[])]));
    // Player 3 is seated, but the resources have not heard of them yet.
    let with_three = sights(&[(1, &[3]), (2, &[]), (3, &[1])]);
    let (_, told) = step(&mut host, start + SIGHT_EVERY, &with_three);
    assert!(told.is_empty());
}

#[test]
fn the_watch_is_forgotten_when_the_last_handler_goes() {
    let fixture = Fixture::new();
    let mut host = host(&fixture, LISTENS);
    let start = Instant::now();
    step(&mut host, start, &sights(&[(1, &[2]), (2, &[])]));
    assert!(host.sight.watch.is_some());
    host.console("stop sight").unwrap();
    host.outgoing();
    let later = start + SIGHT_EVERY;
    let (read, _) = step(&mut host, later, &sights(&[(1, &[]), (2, &[])]));
    assert!(!read);
    assert!(host.sight.watch.is_none() && host.sight.looked.is_none());
    // Started again: a new baseline, which fires nothing.
    host.console("start sight").unwrap();
    host.players(vec![player(1), player(2)]);
    host.outgoing();
    seen_named(&mut host);
    let (read, told) = step(&mut host, later, &sights(&[(1, &[2]), (2, &[1])]));
    assert!(read && told.is_empty());
}
