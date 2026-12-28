// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The script runtime's speed, as a report and never an assertion: one line per case, the best
//! of five runs. Run it on a release build:
//! `cargo test --release -p romevi-script --test speed -- --ignored --nocapture`.
use romevi_script::{Outbound, Runtime, Sandbox};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;
use std::sync::{Arc, atomic::AtomicUsize};
use std::time::{Duration, Instant};

/// The cases, plain Lua that every runtime compiles.
const SUITE: &str = include_str!("speed/suite.lua");
/// An instruction budget no case reaches, so the meter runs but never stops a case.
const UNLIMITED: usize = usize::MAX / 2;
/// How often each case through the API runs; the best run is reported.
const RUNS: usize = 5;
/// The calls of a cheap primitive in the API case.
const PRIMITIVE_CALLS: usize = 100_000;
/// The calls made between two waits in the API case, inside one run's instruction budget.
const CALLS_PER_WAIT: usize = 1_000;
/// The thread resumes in the waiting case.
const RESUMES: usize = 10_000;
/// The wall-clock budget of one server frame in the API cases: more than any frame takes.
const FRAME_BUDGET: Duration = Duration::from_secs(1);

/// Runs the suite in `sandbox` and prints its lines under `title`.
fn report(title: &str, sandbox: &Sandbox) {
    let lua = &sandbox.lua;
    // The cases measure time: 0 lifts the sandbox's memory limit, which some of them reach.
    lua.set_memory_limit(0).unwrap();
    let origin = Instant::now();
    let clock = lua
        .create_function(move |_, ()| Ok(origin.elapsed().as_secs_f64()))
        .unwrap();
    let rust = lua.create_function(|_, ()| Ok(())).unwrap();
    let line = lua
        .create_function(|_, (name, milliseconds): (String, f64)| {
            println!("{name:<28} {milliseconds:>9.1} ms");
            Ok(())
        })
        .unwrap();
    println!("--- {title}");
    lua.load(SUITE)
        .set_name("=speed/suite.lua")
        .call::<()>((clock, rust, line))
        .unwrap();
}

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

/// The best wall-clock time, over [`RUNS`] fresh runtimes, from the start of a resource of
/// `script` until it prints `done`, ticking a server frame per waited millisecond.
fn through_the_api(script: &str) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..RUNS {
        let mut runtime = Runtime::new();
        let started = Instant::now();
        runtime.start(&bundle("speed", script)).unwrap();
        let mut now = Duration::ZERO;
        let mut done = false;
        while !done {
            runtime.tick(now, FRAME_BUDGET);
            now += Duration::from_millis(1);
            done = runtime
                .drain()
                .into_iter()
                .any(|out| matches!(out, Outbound::Log { message, .. } if message == "done"));
            assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
        }
        best = best.min(started.elapsed());
    }
    best
}

#[test]
#[ignore = "a report to run by hand on a release build"]
fn speed_report() {
    let budget = Arc::new(AtomicUsize::new(UNLIMITED));
    report(
        "a server resource",
        &Sandbox::with_budget(budget, false).unwrap(),
    );
    let budget = Arc::new(AtomicUsize::new(UNLIMITED));
    report(
        "in a player's game",
        &Sandbox::for_game(budget, false).unwrap(),
    );

    println!("--- through the API");
    // What each case below holds too: the API is loaded for every resource.
    let start = through_the_api("print('done')");
    println!(
        "{:<28} {:>9.1} ms",
        "a resource starts",
        start.as_secs_f64() * 1000.0
    );
    let calls = through_the_api(&format!(
        "Thread.Create(function()
            for i = 1, {PRIMITIVE_CALLS} do
                Hash.Of('speed')
                if i % {CALLS_PER_WAIT} == 0 then Thread.Wait(0) end
            end
            print('done')
        end)"
    ));
    println!(
        "{:<28} {:>9.1} ms",
        "Hash.Of, 100 k",
        calls.as_secs_f64() * 1000.0
    );
    let waits = through_the_api(&format!(
        "Thread.Create(function()
            for _ = 1, {RESUMES} do Thread.Wait(0) end
            print('done')
        end)"
    ));
    println!(
        "{:<28} {:>9.1} ms",
        "Thread.Wait(0), 10 k",
        waits.as_secs_f64() * 1000.0
    );
}
