// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{API, HOOKS};
use crate::{Outbound, Runtime, surface::bundle};
use mlua::Table;

fn runtime(scripts: &[(&str, &str)]) -> Runtime {
    let mut runtime = Runtime::new();
    for (name, script) in scripts {
        runtime
            .start(&bundle(
                name,
                &[
                    ("manifest.toml", "scripts = ['main.lua']"),
                    ("main.lua", script),
                ],
            ))
            .unwrap();
    }
    runtime
}

/// Run `code` in resource `name` with the helper as `...`.
fn with_api(runtime: &Runtime, name: &str, code: &str) {
    let lua = &runtime.resources[name].vm.lua;
    let api: Table = lua.named_registry_value(API).unwrap();
    lua.load(code).call::<()>(api).unwrap();
}

#[test]
fn hooks_that_ask_hear_every_handler_and_a_waiting_one_allows() {
    let mut runtime = runtime(&[("one", ""), ("two", "")]);
    for name in ["one", "two"] {
        with_api(
            &runtime,
            name,
            r#"
                local api = ...
                api.Listen('Test.OnAsk', function(seat) heard = (heard or 0) + 1 return seat ~= -1 end)
                api.Listen('Test.OnAsk', function() Thread.Wait(10) return false end)
                "#,
        );
        let lua = &runtime.resources[name].vm.lua;
        let hooks: Table = lua.named_registry_value(HOOKS).unwrap();
        let spec: Table = hooks.get("Test.OnAsk").unwrap();
        spec.set("asks", true).unwrap();
        // What Rust passes becomes the handlers' arguments, once per resource.
        spec.set(
            "from",
            lua.load("return function(seat) return seat - 1 end")
                .eval::<mlua::Function>()
                .unwrap(),
        )
        .unwrap();
    }
    assert!(
        !runtime.fire("Test.OnAsk", &[serde_json::json!(0)]),
        "seat -1 refused"
    );
    assert!(runtime.fire("Test.OnAsk", &[serde_json::json!(1)]));
    for name in ["one", "two"] {
        let heard: i64 = runtime.resources[name]
            .vm
            .lua
            .globals()
            .get("heard")
            .unwrap();
        assert_eq!(heard, 2, "every handler ran");
    }
    assert!(runtime.drain().iter().any(|out| matches!(out,
                Outbound::Debug { message, .. } if message.contains("waited before it answered"))),);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn one_object_per_thing_until_it_is_forgotten() {
    let runtime = runtime(&[("things", "")]);
    with_api(
        &runtime,
        "things",
        r#"
            local api = ...
            local Promise = api.Extend('Promise')
            local made = 0
            local function make(key) made = made + 1 return Promise:New(api.PromiseState()) end
            local a = Promise:Cached(3, make)
            assert(Promise:Cached(3, make) == a and made == 1)
            local keyed = { [a] = 'kept' }
            assert(keyed[Promise:Cached(3, make)] == 'kept')
            assert(Promise:Forget(3) == a and Promise:Forget(3) == nil)
            assert(Promise:Cached(3, make) ~= a and made == 2)
            assert(api.Is(a, 'Promise') and not api.Is({}, 'Promise') and api.ClassOf(a) == 'Promise')
            assert(api.Arg('X', 1, 2.0, 'integer') == 2 and math.type(api.Arg('X', 1, 2.0, 'integer')) == 'integer')
            assert(api.Arg('X', 1, nil, 'Vector3?') == nil)
            assert(not pcall(api.Arg, 'X', 1, 2.5, 'integer'))
            assert(api.AsVector(3, 'X', 1, { x = 1, y = 2, z = 3 }) == Vector3(1, 2, 3))
            "#,
    );
}

/// Make hook `id` of resource `name` one that asks.
fn asking(runtime: &Runtime, name: &str, id: &str) {
    let lua = &runtime.resources[name].vm.lua;
    let hooks: Table = lua.named_registry_value(HOOKS).unwrap();
    let spec: Table = hooks.get(id).unwrap();
    spec.set("asks", true).unwrap();
}

/// Global `name` of resource `resource`, as a number (0 when unset).
fn counted(runtime: &Runtime, resource: &str, name: &str) -> i64 {
    let globals = runtime.resources[resource].vm.lua.globals();
    globals
        .get::<Option<i64>>(name)
        .unwrap()
        .unwrap_or_default()
}

#[test]
fn a_cancel_refuses_a_hook_that_asks_and_every_handler_still_runs() {
    let mut runtime = runtime(&[("one", "")]);
    with_api(
        &runtime,
        "one",
        r#"
            local api = ...
            api.Listen('Test.OnAsk', function(no) heard = (heard or 0) + 1 if no then Event.Cancel() end end)
            api.Listen('Test.OnAsk', function() heard = (heard or 0) + 1 end)
            api.Listen('Test.OnAsk', function() Thread.Wait(10) late = pcall(Event.Cancel) and 1 or 2 end)
            "#,
    );
    asking(&runtime, "one", "Test.OnAsk");
    assert!(!runtime.fire("Test.OnAsk", &[serde_json::json!(true)]));
    assert_eq!(counted(&runtime, "one", "heard"), 2, "every handler ran");
    assert!(runtime.fire("Test.OnAsk", &[serde_json::json!(false)]));
    runtime.tick(
        std::time::Duration::from_millis(50),
        std::time::Duration::from_millis(50),
    );
    assert_eq!(
        counted(&runtime, "one", "late"),
        2,
        "a handler that waited cannot cancel any more"
    );
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_cancelled_event_reaches_no_handler_after_the_one_that_cancelled() {
    let mut runtime = runtime(&[("first", ""), ("second", "")]);
    with_api(
        &runtime,
        "first",
        r#"
            Event.On('shop:buy', function() before = 1 end)
            Event.On('shop:buy', function(stop) if stop then Event.Cancel() end end)
            Event.On('shop:buy', function() after = (after or 0) + 1 end)
            "#,
    );
    with_api(
        &runtime,
        "second",
        "Event.On('shop:buy', function() other = (other or 0) + 1 end)",
    );
    assert!(!runtime.fire("event shop:buy", &[serde_json::json!(true)]));
    assert_eq!(counted(&runtime, "first", "before"), 1);
    assert_eq!(counted(&runtime, "first", "after"), 0);
    assert_eq!(counted(&runtime, "second", "other"), 0);
    assert!(runtime.fire("event shop:buy", &[serde_json::json!(false)]));
    assert_eq!(counted(&runtime, "first", "after"), 1);
    assert_eq!(counted(&runtime, "second", "other"), 1);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_cancel_outside_a_handler_or_in_a_hook_that_does_not_ask_is_an_error() {
    let mut runtime = runtime(&[("one", "")]);
    with_api(
        &runtime,
        "one",
        r#"
            local api = ...
            local ok, why = pcall(Event.Cancel)
            assert(not ok and why:find('in a handler of a hook or an event'), why)
            api.Listen('Test.OnTold', function() Event.Cancel() end)
            "#,
    );
    assert!(
        runtime.fire("Test.OnTold", &[]),
        "a hook that does not ask is allowed"
    );
    assert_eq!(runtime.errors.len(), 1, "{:?}", runtime.errors);
    assert!(runtime.errors[0].contains("this hook cannot be cancelled"));
}

/// A player the runtime knows, by id.
fn known(id: u64) -> crate::ScriptPlayer {
    crate::ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}

#[test]
fn the_sight_hooks_hear_two_players_and_not_one_who_is_gone() {
    let mut runtime = runtime(&[(
        "sight",
        "Player.OnSightGained(function(viewer, target) print('gained', viewer.Name, target.Name) end)
         Player.OnSightLost(function(viewer, target) print('lost', viewer.Name, target.Name) end)",
    )]);
    runtime.set_players(&[known(1), known(2)]);
    let ids = |viewer: u64, target: u64| [serde_json::json!(viewer), serde_json::json!(target)];
    assert!(runtime.fire("Player.OnSightGained", &ids(1, 2)));
    assert!(runtime.fire("Player.OnSightLost", &ids(2, 1)));
    // Player 3 is not on the server: no handler runs.
    assert!(runtime.fire("Player.OnSightGained", &ids(1, 3)));
    assert!(runtime.fire("Player.OnSightLost", &ids(3, 2)));
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let printed: Vec<String> = runtime
        .drain()
        .into_iter()
        .filter_map(|outbound| match outbound {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(printed, ["gained p1 p2", "lost p2 p1"]);
}
