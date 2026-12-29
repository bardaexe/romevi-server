// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Parked threads: a thread that awaits sleeps until what it waits for wakes it.

use crate::{Outbound, Runtime, ScriptPlayer, classes::PARKED};
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

/// The wall-clock time a test's tick may take: far more than the scripts need.
const BUDGET: Duration = Duration::from_millis(50);

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: version_hash(&files),
        },
        files,
    }
}

fn started(script: &str) -> Runtime {
    let mut runtime = Runtime::new();
    runtime.start(&bundle("parking", script)).unwrap();
    runtime
}

fn tick(runtime: &mut Runtime, ms: u64) {
    runtime.tick(Duration::from_millis(ms), BUDGET);
}

/// When each of the resource's waiting threads goes on.
fn dues(runtime: &Runtime, name: &str) -> Vec<Duration> {
    let state = runtime.resources[name].state.lock().unwrap();
    state.tasks.iter().map(|task| task.due).collect()
}

fn printed(runtime: &mut Runtime) -> Vec<String> {
    runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect()
}

#[test]
fn a_thread_that_awaits_sleeps_until_a_timer_resolves_its_promise() {
    let mut runtime = started(
        r#"
        local later = Promise.New()
        Thread.Create(function() print('got ' .. later:Await()) end)
        Timer.After(100, function() later:Resolve('later') end)
        "#,
    );
    for ms in [10, 20, 50, 90] {
        tick(&mut runtime, ms);
        assert_eq!(dues(&runtime, "parking"), [PARKED], "at {ms} ms");
    }
    assert!(printed(&mut runtime).is_empty());
    tick(&mut runtime, 100);
    tick(&mut runtime, 110);
    assert_eq!(printed(&mut runtime), ["got later"]);
    assert!(dues(&runtime, "parking").is_empty());
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_thread_woken_while_the_threads_run_goes_on_at_the_next_tick() {
    let mut runtime = started(
        r#"
        local promise = Promise.New()
        Thread.Create(function() print('first ' .. promise:Await()) end)
        Thread.Create(function() Thread.Wait(50) promise:Resolve('settled') end)
        "#,
    );
    tick(&mut runtime, 10);
    assert_eq!(
        dues(&runtime, "parking"),
        [PARKED, Duration::from_millis(60)]
    );
    tick(&mut runtime, 60);
    assert!(
        printed(&mut runtime).is_empty(),
        "not again in the same tick"
    );
    assert_eq!(dues(&runtime, "parking"), [Duration::from_millis(60)]);
    assert!(
        runtime.resources["parking"]
            .state
            .lock()
            .unwrap()
            .woken
            .is_empty()
    );
    tick(&mut runtime, 70);
    assert_eq!(printed(&mut runtime), ["first settled"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_rejected_promise_raises_in_the_thread_that_sleeps_on_it() {
    let mut runtime = started(
        r#"
        local failing = Promise.New()
        Thread.Create(function()
            local ok, why = pcall(failing.Await, failing)
            print(tostring(ok) .. ' ' .. why)
        end)
        Timer.After(100, function() failing:Reject('broken') end)
        "#,
    );
    tick(&mut runtime, 50);
    assert_eq!(dues(&runtime, "parking"), [PARKED]);
    tick(&mut runtime, 100);
    tick(&mut runtime, 110);
    assert_eq!(printed(&mut runtime), ["false broken"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_handler_that_awaits_sleeps_until_it_is_woken() {
    let mut runtime = started(
        r#"
        Event.On('ask', function()
            local asked = Promise.New()
            Timer.After(100, function() asked:Resolve('answered') end)
            print('handler ' .. asked:Await())
        end)
        "#,
    );
    assert!(runtime.fire("event ask", &[]));
    assert_eq!(dues(&runtime, "parking"), [PARKED]);
    tick(&mut runtime, 50);
    assert_eq!(dues(&runtime, "parking"), [PARKED]);
    tick(&mut runtime, 100);
    tick(&mut runtime, 110);
    assert_eq!(printed(&mut runtime), ["handler answered"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn parked_threads_count_toward_the_thread_limit() {
    let mut runtime = started(
        r#"
        local never = Promise.New()
        for i = 1, 128 do Thread.Create(function() never:Await() end) end
        Command.Register('more', function()
            print(select(2, pcall(Thread.Create, function() end)))
        end)
        "#,
    );
    tick(&mut runtime, 10);
    assert_eq!(dues(&runtime, "parking"), [PARKED; 128]);
    runtime.command(0, "more", true).unwrap();
    tick(&mut runtime, 20);
    let out = printed(&mut runtime);
    assert!(
        out.len() == 1 && out[0].contains("at most 128 threads"),
        "{out:?}"
    );
}

#[test]
fn a_script_cannot_park_a_thread_with_its_own_yield() {
    let mut runtime = started(
        r#"
        Thread.Create(function()
            coroutine.yield(0, {}, true)
            print('went on')
        end)
        "#,
    );
    tick(&mut runtime, 10);
    assert_eq!(dues(&runtime, "parking"), [Duration::from_millis(10)]);
    tick(&mut runtime, 20);
    assert_eq!(printed(&mut runtime), ["went on"]);
}

#[test]
fn an_export_whose_callee_awaits_still_returns_to_its_caller() {
    let mut runtime = Runtime::new();
    let provider = r#"
        Resource.Export('Later', function()
            local promise = Promise.New()
            Timer.After(100, function() promise:Resolve('late') end)
            return promise:Await()
        end)
        "#;
    runtime.start(&bundle("provider", provider)).unwrap();
    let consumer = r#"
        Thread.Create(function() print('got ' .. Resource.Import('provider').Later()) end)
        "#;
    runtime.start(&bundle("consumer", consumer)).unwrap();
    for ms in (10..=130).step_by(10) {
        tick(&mut runtime, ms);
    }
    assert_eq!(printed(&mut runtime), ["got late"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_thread_that_awaits_a_native_sleeps_until_the_game_answers() {
    let mut runtime = started(
        r#"
        Command.Register('go', function()
            print('health ' .. Player.Get(3).Native.Await.Entity.GET_ENTITY_HEALTH(Player.Get(3)))
        end)
        "#,
    );
    runtime.player_joined(3);
    runtime.set_players(&[ScriptPlayer {
        id: 3,
        name: "p3".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }]);
    runtime.drain();
    runtime.command(0, "go", true).unwrap();
    let id = runtime
        .drain()
        .into_iter()
        .find_map(|out| match out {
            Outbound::Native { id, .. } => Some(id),
            _ => None,
        })
        .expect("the call goes to the game");
    assert_eq!(dues(&runtime, "parking"), [PARKED]);
    tick(&mut runtime, 10);
    tick(&mut runtime, 20);
    assert_eq!(dues(&runtime, "parking"), [PARKED]);
    assert!(runtime.native_result(3, id, None, &[json!(150)]));
    tick(&mut runtime, 30);
    assert_eq!(printed(&mut runtime), ["health 150"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}
