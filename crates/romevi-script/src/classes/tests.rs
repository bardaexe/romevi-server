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
                &[("manifest.lua", "script 'main.lua'"), ("main.lua", script)],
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
