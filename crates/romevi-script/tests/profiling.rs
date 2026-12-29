// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each resource costs and which of its functions run, as real resources started in a runtime
//! show it; and what looking costs, as a report run by hand.
use romevi_script::{Runtime, recording};
use romevi_session::resource::{self, cache::CachedResource};
use serde_json::json;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// More than a turn of these scripts takes.
const AMPLE: Duration = Duration::from_secs(60);

fn started(scripts: &[(&str, &str)]) -> Runtime {
    let mut runtime = Runtime::new();
    for (name, script) in scripts {
        let files = BTreeMap::from([
            (
                "manifest.toml".to_owned(),
                b"scripts = ['main.lua']".to_vec(),
            ),
            ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ]);
        let info = resource::ResourceInfo {
            name: (*name).into(),
            version_hash: resource::cache::version_hash(&files),
        };
        runtime.start(&CachedResource { info, files }).unwrap();
    }
    runtime
}

#[test]
fn events_bytes_timers_and_threads_are_counted_for_their_resource() {
    let mut runtime = started(&[
        (
            "shop",
            "Nui.OnCallback('buy', function(player, data) return true end)
             Event.On('till:sold', function(what) end)
             Timer.Every(60000, function() end)
             Thread.Create(function() Thread.Wait(60000) end)",
        ),
        (
            "till",
            "Command.Register('sell', function() Event.Emit('till:sold', 'hat') end)",
        ),
    ]);
    runtime.tick(Duration::from_millis(10), AMPLE);
    let before = runtime.figures();
    runtime.command(0, "sell", true).unwrap();
    runtime.tick(Duration::from_millis(20), AMPLE);
    runtime.arriving(120);
    runtime.nui_callback("shop", "buy", (3, 1), &json!(null));
    runtime.count_sent("shop", 45);
    runtime.count_sent("nobody", 45);
    runtime.end_turn();
    let after = runtime.figures();
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    let (shop, till) = (&after["shop"], &after["till"]);
    assert_eq!(till.events_out - before["till"].events_out, 1);
    assert!(shop.events_in > before["shop"].events_in);
    assert_eq!((shop.received, shop.sent), (120, 45));
    assert_eq!((till.received, till.sent), (0, 0));
    assert_eq!((shop.timers, till.timers), (1, 0));
    assert!(shop.waiting_threads >= 1);
    assert!(shop.memory > 0 && shop.script > Duration::ZERO);
}

#[test]
fn a_recording_names_the_functions_with_their_calls() {
    let runtime = &mut started(&[
        (
            "race",
            "local function step(n)
                 return n + 1
             end
             Command.Register('lap', function()
                 local n = 0
                 for i = 1, 50 do n = step(n) end
             end)",
        ),
        ("idle", "print('here')"),
    ]);
    assert!(!runtime.record_start(Some("nobody")));
    assert!(runtime.record_start(Some("race")));
    runtime.command(0, "lap", true).unwrap();
    runtime.command(0, "lap", true).unwrap();
    let recordings = runtime.record_stop();
    assert_eq!(recordings.len(), 1, "only the one asked for");
    assert!(!recordings[0].cut());
    let costs = recording::costliest(&recordings, usize::MAX);
    let step = costs
        .iter()
        .find(|cost| cost.function == "step")
        .unwrap_or_else(|| panic!("{costs:#?}"));
    assert_eq!(
        (step.file.as_str(), step.line, step.calls),
        ("main.lua", 1, 100)
    );
    assert!(runtime.record_stop().is_empty(), "it is over");
    runtime.command(0, "lap", true).unwrap();
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}

/// The function calls of one command in the report.
const CALLS: usize = 5_000;
/// How often each case of the report runs; the best is told.
const RUNS: usize = 20;

/// The cost of the counters and of a recording, on a release build:
/// `cargo test --release -p romevi-script --test profiling -- --ignored --nocapture`.
#[test]
#[ignore = "a report to run by hand on a release build"]
fn what_looking_costs() {
    let script = format!(
        "local function step(n) return n + 1 end
         Command.Register('work', function()
             local n = 0
             for i = 1, {CALLS} do n = step(n) end
         end)
         Event.On('work:nothing', function() end)
         Command.Register('emit', function() Event.Emit('work:nothing') end)"
    );
    let mut runtime = started(&[("work", &script)]);
    let best = |runtime: &mut Runtime, line: &str| {
        let runs = (0..RUNS).map(|_| {
            let began = Instant::now();
            runtime.command(0, line, true).unwrap();
            runtime.tick(Duration::ZERO, AMPLE);
            began.elapsed()
        });
        runs.min().unwrap_or_default()
    };
    let off = best(&mut runtime, "work");
    let event = best(&mut runtime, "emit");
    runtime.record_start(None);
    let on = best(&mut runtime, "work");
    let recorded = runtime.record_stop();
    let off_again = best(&mut runtime, "work");
    println!("{CALLS} calls, not recorded     {off:?}, after a recording {off_again:?}");
    println!("{CALLS} calls, recorded         {on:?}");
    println!("one event out and in           {event:?}");
    let began = Instant::now();
    for _ in 0..RUNS {
        runtime.end_turn();
    }
    println!(
        "the end of a turn              {:?}",
        began.elapsed() / RUNS as u32
    );
    let began = Instant::now();
    let _ = runtime.figures();
    println!("reading the figures            {:?}", began.elapsed());
    let mut file = Vec::new();
    recording::write_speedscope(&recorded, "report", &mut file).unwrap();
    println!("the recording's file           {} bytes", file.len());
}
