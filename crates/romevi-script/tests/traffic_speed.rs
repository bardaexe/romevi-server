// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server's scripts cost while they talk: a tick in which nothing is due, events between
//! resources, messages to pages, pages' calls and natives. A report, never an assertion. Run it on
//! a release build:
//! `cargo test --release -p romevi-script --test traffic_speed -- --ignored --nocapture`.

use romevi_script::{Runtime, ScriptPlayer};
use romevi_session::resource::{self, cache::CachedResource};
use serde_json::json;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How often each case is timed; the best is reported.
const ROUNDS: usize = 9;
/// The ticks of one round.
const TICKS: u32 = 400;
/// The resources of a full server, and the waiting threads of each.
const RESOURCES: usize = 60;
const THREADS: usize = 4;
/// What a script does in each tick of the talking cases.
const EACH_TICK: u32 = 20;
/// The players on the server.
const PLAYERS: u64 = 100;
/// More than any tick takes.
const BUDGET: Duration = Duration::from_secs(1);

fn bundle(name: &str, script: &str) -> CachedResource {
    let files: BTreeMap<String, Vec<u8>> = [
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]
    .into();
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("player {id}"),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}

fn started<'a>(resources: impl IntoIterator<Item = (&'a str, &'a str)>) -> Runtime {
    let mut runtime = Runtime::new();
    let players: Vec<ScriptPlayer> = (1..=PLAYERS).map(player).collect();
    for player in &players {
        runtime.player_joined(player.id);
    }
    runtime.set_players(&players);
    for (name, script) in resources {
        runtime.start(&bundle(name, script)).unwrap();
    }
    runtime
}

/// The best round of [`TICKS`] ticks, `also` called before each.
fn ticks(runtime: &mut Runtime, mut also: impl FnMut(&mut Runtime)) -> Duration {
    let mut out = Vec::new();
    let mut now = Duration::ZERO;
    let mut best = Duration::MAX;
    for _ in 0..=ROUNDS {
        let began = Instant::now();
        for _ in 0..TICKS {
            now += Duration::from_millis(1);
            also(runtime);
            runtime.tick(now, BUDGET);
            runtime.drain_into(&mut out);
            out.clear();
        }
        best = best.min(began.elapsed());
    }
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    best
}

/// Microseconds of `took` for each of `parts` of a round.
fn each(took: Duration, parts: u32) -> f64 {
    took.as_secs_f64() * 1e6 / f64::from(parts)
}

/// A script that does `what` `times` times in every tick.
fn busy(before: &str, what: &str, times: u32) -> String {
    format!(
        "{before}\nThread.Create(function()\n while true do\n \
         for i = 1, {times} do {what} end\n Thread.Wait(0)\n end\nend)"
    )
}

#[test]
#[ignore = "a report to run by hand on a release build"]
fn traffic_speed_report() {
    let idle = "for _ = 1, THREADS do\n Thread.Create(function() \
                while true do Thread.Wait(100000000) end end)\nend\n\
                Player.OnLeft(function() end)"
        .replace("THREADS", &THREADS.to_string());
    let names: Vec<String> = (0..RESOURCES).map(|index| format!("idle{index}")).collect();
    let mut runtime = started(names.iter().map(|name| (name.as_str(), idle.as_str())));
    let took = ticks(&mut runtime, |_| {});
    println!(
        "{:<46} {:>8.2} us a tick",
        format!("nothing due, {RESOURCES} resources x {THREADS} threads"),
        each(took, TICKS)
    );
    drop(runtime);

    let base = ticks(
        &mut started([("a", busy("", "", EACH_TICK).as_str())]),
        |_| {},
    );
    let report_of = |name: &str, took: Duration, times: u32| {
        println!(
            "{name:<46} {:>8.2} us each",
            each(took.saturating_sub(base), TICKS * times)
        );
    };
    let report = |name: &str, took: Duration| report_of(name, took, EACH_TICK);
    let hears = "Event.On('paid', function(who, what) end)";
    let emits = busy(
        "",
        "Event.Emit('paid', i, { amount = 5, from = 'bank', items = { 1, 2, 3 } })",
        EACH_TICK,
    );
    let mut runtime = started([
        ("a", emits.as_str()),
        ("b", hears),
        ("c", hears),
        ("d", hears),
    ]);
    report(
        "an event, three resources hear it",
        ticks(&mut runtime, |_| {}),
    );

    let row = "local rows = {} for i = 1, ROWS do rows[i] = \
               { id = i, name = 'item ' .. i, count = i * 3, weight = 0.5 } end";
    // The larger one less often: a thread runs 100,000 instructions between two waits.
    for (name, rows, times) in [
        ("a small message to one page", 1, EACH_TICK),
        ("a message of 50 rows to one page", 50, 2),
    ] {
        let before = row.replace("ROWS", &rows.to_string());
        let script = busy(&before, "Nui.Send(1, rows)", times);
        let took = ticks(&mut started([("a", script.as_str())]), |_| {});
        report_of(name, took, times);
    }
    let script = busy(
        "",
        "Player.Get(1).Native.Entity.SET_ENTITY_HEADING(Player.Get(1), 1.5)",
        EACH_TICK,
    );
    report(
        "a native sent to a player's game",
        ticks(&mut started([("a", script.as_str())]), |_| {}),
    );

    let answers =
        "Nui.OnCallback('buy', function(player, data) return { ok = true, id = data.id } end)";
    let body = json!({"id": 5, "count": 2});
    let mut runtime = started([("a", answers)]);
    let took = ticks(&mut runtime, |runtime| {
        for id in 0..u64::from(EACH_TICK) {
            runtime.nui_callback("a", "buy", (1, id), &body);
        }
    });
    report("a page's call answered", took);
}
