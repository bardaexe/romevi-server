// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The counted functions beside Lua's own: the same results and errors, and the limit reached.
use crate::sandbox::{INSTRUCTIONS, Sandbox};
use mlua::{Lua, LuaOptions, MultiValue, StdLib};
use std::{
    sync::{Arc, atomic::AtomicUsize, mpsc},
    time::Duration,
};

/// How long a case may take: far more than any needs, so only one that never ends meets it.
const HANGS: Duration = Duration::from_secs(60);

/// Run `case`; when it has not ended after [`HANGS`], say its name and end the process.
fn bounded<T>(name: &str, case: impl FnOnce() -> T) -> T {
    let (ended, waits) = mpsc::channel::<()>();
    let hung = name.to_owned();
    let watchdog = std::thread::spawn(move || {
        if waits.recv_timeout(HANGS) == Err(mpsc::RecvTimeoutError::Timeout) {
            eprintln!("no limit stopped it: {hung}");
            std::process::abort();
        }
    });
    let result = case();
    drop(ended);
    watchdog.join().unwrap();
    result
}

/// A server's sandbox and a game's, each on a full budget.
fn both() -> [(&'static str, Sandbox); 2] {
    let budget = || Arc::new(AtomicUsize::new(INSTRUCTIONS));
    [
        ("server", Sandbox::with_budget(budget()).unwrap()),
        ("game", Sandbox::for_game(budget()).unwrap()),
    ]
}

/// Bodies of a function over `t`, a list of 3, 1, 2, and `s`, a text: with Lua's own functions and
/// with ours they give the same.
const BODIES: &[&str] = &[
    "table.insert(t, 9) return t",
    "table.insert(t, 1, 9) return t",
    "table.insert(t, 9, 0)",
    "table.insert(t, 'x', 0)",
    "table.insert(t)",
    "table.insert(nil, 1)",
    "return table.remove(t), t",
    "return table.remove(t, 1), t",
    "return table.remove(t, 4), t",
    "return table.remove(t, 9)",
    "return table.concat(t, ','), table.concat(t, ',', 2), table.concat(t, '', 3, 1)",
    "return table.concat(t, ',', 1, 5)",
    "return table.concat({ {} })",
    "return table.unpack(t)",
    "return table.unpack(t, 2, 5)",
    "return table.unpack(t, 1, 1 << 40)",
    "table.sort(t) return t",
    "table.sort(t, function(a, b) return a > b end) return t",
    "table.sort({ 1, 'a' })",
];
/// The same, without `t`'s own length to try.
const TEXTS: &[&str] = &[
    "return table.move(t, 2, 3, 1), table.move(t, 1, 3, 2), table.move(t, 1, 2, 1, {})",
    "return table.move(t, 1, 'x', 1)",
    "return ('ab'):rep(3, '-'), ('x'):rep(0), ('x'):rep(-1), ('abc'):rep(100)",
    "return ('x'):rep('y')",
    "return s:find('world'), s:find('o', 6), s:find('o', -3), s:find('', 20), s:find('', 99)",
    "return s:find('l.', 1, true), s:find('a.b', 1, true), s:find('l.'), s:find('(o)')",
    "return s:find('hello', '1'), s:find('hello', 0), s:find('hello', -99), s:find('zzz')",
    "return s:find('o', 'x')",
    "return s:find('o', 1.5)",
    "return s:find()",
    "return s:find({})",
    "return s:find(1), (12):rep(2)",
    "return string.find(1213, 13), string.find('a\\0b', 'b')",
];

/// What `body` gives, tables written out, or its error; `own_length`: `t` has a `__len`.
fn outcome(lua: &Lua, body: &str, own_length: bool) -> String {
    let meta = if own_length {
        "{ __len = function(t) return rawlen(t) end }"
    } else {
        "nil"
    };
    let code = format!(
        "local function show(value)
             if type(value) ~= 'table' then return math.type(value) or type(value), tostring(value) end
             local parts = {{}}
             for i = 1, rawlen(value) do parts[i] = tostring(value[i]) end
             return 'table', table.concat(parts, ' ')
         end
         local function write(ok, ...)
             local out = {{ tostring(ok) }}
             for i = 1, select('#', ...) do
                 out[i + 1] = table.concat({{ show((select(i, ...))) }}, ':')
             end
             return table.concat(out, ', ')
         end
         local t, s = setmetatable({{ 3, 1, 2 }}, {meta}), 'hello world a.b'
         return write(pcall(function()
             {body}
         end))"
    );
    let run = || lua.load(code).set_name("=main.lua").eval::<MultiValue>();
    let values = bounded(body, run).unwrap();
    values[0].to_string().unwrap()
}

#[test]
fn results_and_errors_are_lua_s_own() {
    let libraries = StdLib::STRING | StdLib::TABLE | StdLib::MATH;
    let original = Lua::new_with(libraries, LuaOptions::new()).unwrap();
    // Each case on a run's own budget: all of them end at once in Lua.
    let ours = || {
        let budget = Arc::new(AtomicUsize::new(INSTRUCTIONS));
        Sandbox::with_budget(budget).unwrap().lua
    };
    for body in BODIES.iter().chain(TEXTS) {
        assert_eq!(
            outcome(&ours(), body, false),
            outcome(&original, body, false),
            "{body}"
        );
    }
    // A table with its own length: the results; its errors keep their words.
    for body in BODIES.iter().filter(|body| body.contains("return")) {
        let (given, theirs) = (outcome(&ours(), body, true), outcome(&original, body, true));
        if theirs.starts_with("true") {
            assert_eq!(given, theirs, "{body}");
        } else {
            assert!(given.starts_with("false"), "{body}: {given}");
        }
    }
}

/// Lists and texts of an ordinary size fit in one run, as they always did.
#[test]
fn ordinary_loops_fit_in_one_run() {
    for (side, sandbox) in both() {
        let code = b"local t = {}
            for i = 1, 5000 do table.insert(t, i) end
            for i = 1, 100 do table.insert(t, 1, i) end
            for i = 1, 100 do table.remove(t, 1) end
            table.sort(t)
            assert(#t == 5000 and t[1] == 1 and t[5000] == 5000)
            assert(#table.concat(t) == 18893)
            local text = ('x'):rep(1 << 20)
            assert(text:find('y', 1, true) == nil and #text == 1 << 20)";
        bounded(side, || sandbox.exec(code, "=main.lua"))
            .unwrap_or_else(|error| panic!("{side}: {error}"));
    }
}

#[test]
fn long_loops_stop_on_the_limit() {
    let far = "setmetatable({}, { __len = function() return 1 << 60 end })";
    let empty = "setmetatable({}, { __len = function() return 1 << 60 end,
        __index = function() return '' end })";
    // A length that is short when it is counted and long when it is used.
    let turns = "(function() local n = 0 return setmetatable({}, { __len = function()
        n = n + 1 return n == 1 and 0 or 1 << 60 end }) end)()";
    let list = "local t = {} for i = 1, 20000 do t[i] = i end";
    let texts = "local text, wanted = ('a'):rep(1 << 21), ('a'):rep(1 << 20) .. 'b'";
    let calls = [
        "table.move({}, 1, 1 << 60, 1)".to_owned(),
        "table.move({}, 1, 1 << 60, 2)".to_owned(),
        "table.concat(setmetatable({}, { __index = table.concat }), '', 1, 1 << 60)".to_owned(),
        format!("table.insert({far}, 1, 0)"),
        format!("table.remove({far}, 1)"),
        format!("table.concat({empty})"),
        // One longer than a stack fails at once, as Lua's does; this one a stack holds.
        "while true do table.unpack(setmetatable({}, { __len = function() return 100000 end })) end"
            .to_owned(),
        format!("table.sort({far}, function() return false end)"),
        format!("while true do table.insert({turns}, 1, 0) end"),
        format!("while true do table.remove({turns}, 1) end"),
        // Loops of a size a state can hold, again and again.
        "while true do table.unpack({}, 1, 100000) end".to_owned(),
        "while true do local s = ('x'):rep(1 << 20) end".to_owned(),
        format!("{list} while true do table.sort(t) end"),
        format!("{list} while true do table.insert(t, 1, 0) table.remove(t, 1) end"),
        format!("{texts} while true do text:find(wanted, 1, true) end"),
        format!("{texts} while true do text:find(wanted) end"),
    ];
    for call in &calls {
        for (side, sandbox) in both() {
            let run = || sandbox.exec(call.as_bytes(), "=main.lua");
            let error = bounded(&format!("{side}: {call}"), run).unwrap_err();
            let error = error.to_string();
            assert!(
                error.contains("resource instruction limit"),
                "{side}: {call}: {error}"
            );
        }
    }
}
