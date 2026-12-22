// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// Each function against Pluto's original over calls the original survives, then the calls it
// does not: those only ours are given.
use super::*;
use crate::{Sandbox, sandbox::watchdog::bounded};
use mlua::{LuaOptions, MultiValue, StdLib};

/// Expressions whose result must be the same with Pluto's own functions and with ours.
const CALLS: &[&str] = &[
    "table.keys({ 'a', 'b' })",
    "table.values({ 'a', 'b' })",
    "table.values({ x = 1 })",
    "table.invert({ 'a', 'b' })",
    "table.invert({ x = 'y' })",
    "table.clone({ 1, { 2, { 3 } } })",
    "table.clone({ 1, { 2 } }, 1)",
    "table.clone({}, 0)",
    "table.slice({ 1, 2, 3, 4 }, 2, 3)",
    "table.slice({ 1, 2, 3, 4 }, -2)",
    "table.slice({ 1, 2, 3, 4 }, 2, -2)",
    "table.slice({ 1, 2, 3, 4 }, 3, 99)",
    "table.slice({ 1, 2, 3, 4 }, 0, 2)",
    "table.slice({ 1, 2, 3, 4 })",
    "table.modget({ 'a', 'b', 'c' }, 4)",
    "table.modget({ 'a', 'b', 'c' }, 0)",
    "table.modget({ 'a', 'b', 'c' }, 3)",
    "(function() local t = { 1, 2 } table.modset(t, 3, 'x') return t end)()",
    "math.sdiv(7, 2), math.sdiv(-7, 2), math.sdiv(7, -2), math.sdiv(-6, 2)",
    "math.smod(7, 3), math.smod(-7, 3), math.smod(7, -3)",
    "math.udiv(7, 2), math.udiv(-1, 2), math.udiv(-1, -2), math.udiv(1, -2), math.udiv(-1, 1)",
    "math.umod(7, 2), math.umod(-1, 10), math.umod(-1, -2), math.umod(1, -2)",
    "math.sdiv(1.5, 2)",
    "math.sdiv('8', 2.0)",
    "math.sdiv({}, 1)",
    "utonumber('1.5'), utonumber('ff', 16), utostring(1.5), string.uformat('%.2f|%d', 1.5, 3)",
    "('abc'):contains('b'), ('abc'):contains('d'), ('abc'):contains(''), ('a.b'):contains('.')",
    "('a=b=c'):partition('=')",
    "('a=b=c'):partition('=', true)",
    "('abc'):partition('x')",
    "('abc'):partition('')",
    "('abc'):partition('', true)",
    "('a,b,,c'):split(',')",
    "('a,b,c'):split(',', 2)",
    "('a,b,c'):split(',', 1)",
    "('a,b,c'):split(',', 0)",
    "('abc'):split('')",
    "('abc'):split('', 2)",
    "(''):split(',')",
    "(''):split('')",
    "('a--b'):split('--')",
    "('aaa'):split('aa')",
    "('abc'):split({})",
    "string.fromhex('48656C6c6f'), string.fromhex('48 65'), string.fromhex('486'), string.fromhex('')",
    "compareversions('1.2.3', '1.2.4'), compareversions('1.10', '1.9'), compareversions('1', '1.0')",
    "(function() local t = { 1, 2, 3 } table.insert(t, 4) table.insert(t, 1, 0) return t end)()",
    "table.insert({ 1 }, 5, 0)",
    "table.insert({ 1 })",
    "table.insert({ 1 }, 'x', 0)",
    "(function() local t = { 1, 2, 3 } return table.remove(t), table.remove(t, 1), t end)()",
    "table.remove({}), table.remove({}, 0), table.remove({ 1 }, 2)",
    "table.remove({ 1 }, 7)",
    "table.move({ 1, 2, 3 }, 2, 3, 1), table.move({ 1, 2 }, 1, 2, 2), table.move({ 1 }, 1, 0, 5)",
    "table.move({ 1, 2 }, 1, 2, 1, {})",
    "table.concat({ 1, 'a', 2.5 }, '-'), table.concat({}), table.concat({ 1, 2, 3 }, ',', 2, 3)",
    "table.concat({ 1, {}, 3 })",
    "table.unpack({ 1, 2, 3 })",
    "table.unpack({ 1, nil, 3 }, 1, 3)",
    "table.unpack({}, 1, 1 << 40)",
    "(function() local t = { 3, 1, 2 } table.sort(t) return t end)()",
    "table.sorted({ 3, 1, 2 }, function(a, b) return a > b end)",
    "table.sort({ 1, 'a' })",
    "('ab'):rep(3, '-'), ('x'):rep(0), ('x'):rep(-1), ('abc'):rep(200)",
    "('kitten'):levenshtein('sitting'), (''):levenshtein('abc')",
    "range(3), range(2, 4), range(1, 9, 3), range(3, 1)",
    "table.create(4), table.create(100, 100)",
    "compareversions('1.0-rc1', '1.0'), compareversions('1.0', '1.0-rc1'), compareversions('a', 'b')",
];

/// A value written out, tables with their keys sorted.
const SHOW: &str = r#"
local function show(value)
    if type(value) ~= 'table' then return math.type(value) or type(value), tostring(value) end
    local parts = {}
    for key, inner in pairs(value) do
        parts[#parts + 1] = tostring(key) .. '=' .. table.concat({ show(inner) }, ':')
    end
    table.sort(parts)
    return 'table', '{' .. table.concat(parts, ' ') .. '}'
end
return function(ok, ...)
    if not ok then return 'error' end
    local out = {}
    for index = 1, select('#', ...) do
        out[index] = table.concat({ show((select(index, ...))) }, ':')
    end
    return table.concat(out, ', ')
end
"#;

fn shown(lua: &Lua, call: &str) -> String {
    let show: mlua::Function = lua.load(SHOW).eval().unwrap();
    let code = format!("return pcall(function() return {call} end)");
    let values = bounded(call, || lua.load(code).eval::<MultiValue>()).unwrap();
    show.call(values).unwrap()
}

#[test]
fn each_gives_what_pluto_s_own_gives() {
    let libraries = StdLib::STRING | StdLib::TABLE | StdLib::MATH;
    let original = Lua::new_with(libraries, LuaOptions::new()).unwrap();
    let ours = Sandbox::scratch(false).unwrap().lua;
    for call in CALLS {
        assert_eq!(shown(&ours, call), shown(&original, call), "{call}");
    }
}

#[test]
fn what_would_end_the_process_is_an_error_at_the_script_s_line() {
    let lua = Sandbox::scratch(false).unwrap().lua;
    for call in [
        "table.keys(1)",
        "table.values('x')",
        "table.invert(nil)",
        "table.keys(print)",
        "table.modget({}, 1)",
        "table.modset({}, 1, 2)",
        "math.sdiv(1, 0)",
        "math.smod(1, 0)",
        "math.udiv(1, 0)",
        "math.umod(1, 0)",
    ] {
        let error = lua
            .load(format!("\nlocal value = {call}\n"))
            .set_name("@hud/server.pluto")
            .exec()
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("hud/server.pluto:2: bad argument"),
            "{call}: {error}"
        );
    }
    // The one signed division that does not fit gives what Lua's own division gives.
    let least: (i64, i64) = lua
        .load("return math.sdiv(math.mininteger, -1), math.smod(math.mininteger, -1)")
        .eval()
        .unwrap();
    assert_eq!(least, (i64::MIN, 0));
}

#[test]
fn a_far_start_and_an_endless_table_stop_on_the_limits() {
    for code in [
        "table.slice({}, math.mininteger, 0)",
        "local t = {} t.t = t table.clone(t, math.maxinteger)",
        "local t = {} t.a = t t.b = t table.clone(t)",
    ] {
        let sandbox = Sandbox::new().unwrap();
        let error = bounded(code.as_ref(), || {
            sandbox.exec(code.as_bytes(), "@hud/server.pluto")
        })
        .unwrap_err()
        .to_string();
        assert!(
            [
                "resource instruction limit",
                "not enough memory",
                "stack overflow"
            ]
            .iter()
            .any(|limit| error.contains(limit)),
            "{code}: {error}"
        );
    }
}

/// The longest texts a state can hold two of, made so that a search that compares again at every
/// place needs trillions of steps: the first and the second MiB of the code below.
const TEXT_MIB: usize = 8;
const WANTED_MIB: usize = 4;

#[test]
fn long_texts_that_nearly_match_are_searched_at_once_or_stop_on_the_limit() {
    for call in [
        "return text:contains(wanted)",
        "return (text:partition(wanted))",
        "return (text:partition(wanted, true))",
        "return #text:split(wanted)",
        "return #text:replace(wanted, '')",
        "return text:rfind(wanted, nil, true)",
        "return wanted in text",
    ] {
        for game in [false, true] {
            // A state that has the memory for the texts, and one run's instructions for the call.
            let budget = Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS));
            let sandbox = if game {
                Sandbox::for_game(Arc::clone(&budget), false).unwrap()
            } else {
                Sandbox::with_budget(Arc::clone(&budget), false).unwrap()
            };
            sandbox.lua.set_memory_limit(0).unwrap();
            let text = "a".repeat(TEXT_MIB << 20);
            let wanted = format!("{}b", "a".repeat(WANTED_MIB << 20));
            let globals = sandbox.lua.globals();
            globals.set("text", text).unwrap();
            globals.set("wanted", wanted).unwrap();
            // Done, or stopped by the limit: a search that is neither does not end this test.
            if let Err(error) = bounded(call, || sandbox.lua.load(call).exec()) {
                let error = error.to_string();
                assert!(
                    error.contains("resource instruction limit"),
                    "{call}: {error}"
                );
            }
        }
    }
}

/// Lists and texts of an ordinary size cost a script what they always did.
#[test]
fn ordinary_loops_fit_in_one_run() {
    let sandbox = Sandbox::new().unwrap();
    let code = "local t = {}
        for i = 1, 2000 do table.insert(t, i) end
        for i = 1, 300 do table.insert(t, 1, i) end
        for i = 1, 300 do table.remove(t, 1) end
        table.sort(t)
        assert(#t == 2000 and t[1] == 1 and t[2000] == 2000)
        assert(#table.concat(t, ',') == 8892)
        assert(#('x'):rep(1 << 20) == 1 << 20)
        assert(#range(10000) == 10000 and #{ table.unpack(range(200)) } == 200)";
    bounded(code.as_ref(), || {
        sandbox.exec(code.as_bytes(), "@hud/server.pluto")
    })
    .unwrap();
}

/// A length a script makes up, or a range it names, does not hold one call: each stops on the
/// instruction limit, on the server and in a game.
#[test]
fn a_made_up_length_or_range_stops_on_the_limit() {
    let far = "setmetatable({}, { __len = function() return 1 << 60 end })";
    let empty = "setmetatable({}, { __len = function() return 1 << 60 end,
        __index = function() return '' end })";
    // A length that is short when it is counted and long when it is used.
    let turns = "(function() local n = 0 return setmetatable({}, { __len = function()
        n = n + 1 return n == 1 and 0 or 1 << 60 end }) end)()";
    let calls = [
        "table.move({}, 1, 1 << 60, 1)".to_owned(),
        "table.move({}, 1, 1 << 60, 2)".to_owned(),
        format!("table.insert({far}, 1, 0)"),
        format!("table.remove({far}, 1)"),
        format!("table.concat({empty})"),
        // `table.concat` as `__index` gives '' for every place, without one instruction.
        "table.concat(setmetatable({}, { __index = table.concat }), '', 1, 1 << 60)".to_owned(),
        format!("table.sort({far}, function() return false end)"),
        // One longer than a stack fails at once, as Lua's does; this one a stack holds.
        "while true do table.unpack(setmetatable({}, { __len = function() return 100000 end })) end"
            .to_owned(),
        format!("while true do table.insert({turns}, 1, 0) end"),
        format!("while true do table.remove({turns}, 1) end"),
        // Loops of a size a state can hold, again and again.
        "while true do table.unpack({}, 1, 100000) end".to_owned(),
        "local t = range(100000) while true do table.sort(t) end".to_owned(),
        "local t = range(100000) while true do table.sorted(t) end".to_owned(),
        "local t = range(100000) while true do table.insert(t, 1, 0) table.remove(t, 1) end"
            .to_owned(),
        "while true do table.create(100000) end".to_owned(),
        "while true do local s = ('x'):rep(1 << 20) end".to_owned(),
        "while true do local t = range(100000) end".to_owned(),
        "local s = ('x'):rep(1000) while true do s:levenshtein(s) end".to_owned(),
    ];
    for game in [false, true] {
        for call in &calls {
            let budget = Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS));
            let sandbox = if game {
                Sandbox::for_game(budget, false).unwrap()
            } else {
                Sandbox::with_budget(budget, false).unwrap()
            };
            let error = bounded(call.as_ref(), || {
                sandbox.exec(call.as_bytes(), "@hud/server.pluto")
            })
            .unwrap_err()
            .to_string();
            assert!(
                error.contains("resource instruction limit"),
                "{call}: {error}"
            );
        }
    }
}

/// The counted functions raise as Pluto's own do: at the script's line, with the same words.
#[test]
fn a_counted_function_s_errors_name_the_script_s_line() {
    let lua = Sandbox::scratch(false).unwrap().lua;
    let own_length = "setmetatable({ 1 }, { __len = function() return 1 end })";
    for (call, words) in [
        (
            "table.insert({ 1 }, 5, 0)".to_owned(),
            "bad argument #2 to 'insert' (position out of bounds)",
        ),
        (
            "table.insert(nil, 1)".to_owned(),
            "bad argument #1 to 'insert' (table expected, got nil)",
        ),
        (
            format!("table.insert({own_length}, 5, 0)"),
            "bad argument #2 to 'insert' (position out of bounds)",
        ),
        (
            format!("table.remove({own_length}, 5)"),
            "bad argument #2 to 'remove' (position out of bounds)",
        ),
    ] {
        let error = lua
            .load(format!("\n{call}\n"))
            .set_name("@hud/server.pluto")
            .exec()
            .unwrap_err()
            .to_string();
        let expected = format!("hud/server.pluto:2: {words}");
        assert!(error.contains(&expected), "{call}: {error}");
    }
}

/// A table with a `__len` of its own works as it does in Pluto.
#[test]
fn a_table_with_its_own_length_works_as_in_pluto() {
    let libraries = StdLib::STRING | StdLib::TABLE | StdLib::MATH;
    let original = Lua::new_with(libraries, LuaOptions::new()).unwrap();
    let ours = Sandbox::scratch(false).unwrap().lua;
    for body in [
        "table.insert(t, 9) return t",
        "table.insert(t, 1, 9) return t",
        "return table.remove(t), t",
        "return table.remove(t, 1), t",
        "return table.remove(t, 4), t",
        "return table.concat(t, ','), table.concat(t, ',', 2)",
        "return table.unpack(t)",
        "return table.unpack(t, 2, 3)",
        "return table.unpack(t, 1, 1 << 40)",
        "table.sort(t) return t",
        "return table.sorted(t, function(a, b) return a > b end)",
    ] {
        let call = format!(
            "(function() local t = setmetatable({{ 3, 1, 2 }}, {{ __len = function(t) return rawlen(t) end }})
             {body} end)()"
        );
        assert_eq!(shown(&ours, &call), shown(&original, &call), "{body}");
    }
}
