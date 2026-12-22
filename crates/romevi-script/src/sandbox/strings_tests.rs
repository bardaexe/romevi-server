// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// Each of these functions against Pluto's original over a table of calls: the same results,
// or an error from both.
use super::*;
use crate::sandbox::watchdog::bounded;
use mlua::{LuaOptions, StdLib};
use std::sync::atomic::AtomicUsize;

/// Calls of each function, as the text of their arguments.
const CALLS: &[(&str, &str)] = &[
    ("lower", "'HeLLo World'"),
    ("lower", "'HELLO', 2"),
    ("lower", "'HELLO', -1"),
    ("lower", "'HELLO', 9"),
    ("lower", "'A\\0B', 1"),
    ("lower", "'ÀB'"),
    ("lower", "12"),
    ("lower", "{}"),
    ("upper", "'hello'"),
    ("upper", "'hello', '3'"),
    ("upper", "'hello', 2.5"),
    ("upper", "''"),
    ("upper", "'', 1"),
    ("lstrip", "'  x  '"),
    ("lstrip", "'xxabxx', 'x'"),
    ("lstrip", "'xxxx', 'x'"),
    ("rstrip", "'  x  '"),
    ("rstrip", "'xxabxx', 'x'"),
    ("rstrip", "'\\0 x \\t\\0'"),
    ("strip", "'  x y  '"),
    ("strip", "'abcba', 'ab'"),
    ("strip", "'', 'a'"),
    ("strip", "'aaa', 'a'"),
    ("strip", "123"),
    ("strip", "'x', {}"),
    ("truncate", "'hello world', 5"),
    ("truncate", "'hello world', 5, true"),
    ("truncate", "'hello world', 2, true"),
    ("truncate", "'hello', 5"),
    ("truncate", "12345, 5"),
    ("truncate", "'hi', 10, true"),
    ("truncate", "'hello', -1"),
    ("truncate", "'hello', 2.5"),
    ("truncate", "'hello', 'x'"),
    ("truncate", "'hello'"),
    ("replace", "'a.b.c', '.', '-'"),
    ("replace", "'a.b.c', '.', ''"),
    ("replace", "'a.b.c', '.', '--', 1"),
    ("replace", "'aaaa', 'aa', 'b'"),
    ("replace", "'aaaa', 'a', 'aa', 3"),
    ("replace", "'', 'a', 'b'"),
    ("replace", "'abc', '', 'b'"),
    ("replace", "'abc', 'b', 'x', -1"),
    ("replace", "'abc', 'b', {}"),
    ("replace", "'a1a1', 1, 2"),
    ("formatint", "1234567"),
    ("formatint", "-1234567"),
    ("formatint", "'+1234567', ' '"),
    ("formatint", "1234567, '.', 2"),
    ("formatint", "12"),
    ("formatint", "'12-34'"),
    ("formatint", "'12a'"),
    ("formatint", "1.5"),
    ("formatint", "true"),
    ("formatint", "1234, ',,'"),
    ("formatint", "1234, ',', 0"),
    ("formatint", "1234, ',', -2"),
];

fn state() -> Lua {
    Lua::new_with(StdLib::STRING, LuaOptions::new()).unwrap()
}

/// What one call gave: `ok` and each value as `type:text`, or `error`.
fn outcome(lua: &Lua, function: &str, arguments: &str) -> String {
    let code = format!("return pcall(string.{function}, {arguments})");
    let values: Vec<Value> = lua
        .load(code)
        .eval::<mlua::MultiValue>()
        .unwrap()
        .into_iter()
        .collect();
    match values.first() {
        Some(Value::Boolean(true)) => values[1..]
            .iter()
            .map(|value| {
                let shown = lua.coerce_string(value.clone()).ok().flatten();
                let shown = shown.map(|text| text.to_string_lossy()).unwrap_or_default();
                format!("{}:{shown:?}", value.type_name())
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => "error".to_owned(),
    }
}

#[test]
fn each_gives_what_pluto_s_own_gives() {
    let original = state();
    let ours = state();
    install(&ours, &Arc::new(AtomicUsize::new(usize::MAX / 2))).unwrap();
    for (function, arguments) in CALLS {
        assert_eq!(
            outcome(&ours, function, arguments),
            outcome(&original, function, arguments),
            "string.{function}({arguments})"
        );
    }
}

#[test]
fn errors_name_the_script_s_line_and_a_huge_replace_fails_inside_the_limit() {
    let lua = state();
    install(&lua, &Arc::new(AtomicUsize::new(usize::MAX / 2))).unwrap();
    let error = lua
        .load("\nstring.replace('abc', '', 'x')")
        .set_name("=main.lua")
        .exec()
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("main.lua:2: argument 'original'"),
        "{error}"
    );
    // A text that would grow past what a state may hold stops instead of filling the host.
    let grown = lua
        .load("local big = ('x'):rep(1 << 20) return string.replace(big, 'x', ('y'):rep(64))")
        .exec()
        .unwrap_err();
    assert!(grown.to_string().contains("not enough memory"), "{grown}");
}

#[test]
fn replace_stops_on_the_instruction_budget() {
    let lua = state();
    let budget = Arc::new(AtomicUsize::new(1000));
    install(&lua, &budget).unwrap();
    let run = || {
        lua.load("return string.replace(('a'):rep(1000000), 'b', 'c')")
            .exec()
    };
    let error = bounded("replace", run).unwrap_err();
    assert!(
        error.to_string().contains("resource instruction limit"),
        "{error}"
    );
}
