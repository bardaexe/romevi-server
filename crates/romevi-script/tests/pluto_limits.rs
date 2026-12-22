// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The limits hold on Pluto: memory, instructions, and the C++ heap outside both. The tests run
//! one at a time, because the C++ block count is the whole process's.
use romevi_script::{Sandbox, mlua};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::Duration;

/// One run's instructions.
const BUDGET: usize = 100_000;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner())
}

/// How long a case may take: far more than any needs, so only one that never ends meets it.
const HANGS: Duration = Duration::from_secs(60);

/// Run `case`; when it has not ended after [`HANGS`], say its name and end the process, so a loop
/// no limit stops fails the run instead of holding it.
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

struct State {
    side: &'static str,
    budget: Arc<AtomicUsize>,
    sandbox: Sandbox,
}

fn states() -> [State; 2] {
    let make = |side, make: fn(Arc<AtomicUsize>, bool) -> mlua::Result<Sandbox>| {
        let budget = Arc::new(AtomicUsize::new(BUDGET));
        let sandbox = make(Arc::clone(&budget), false).unwrap();
        State {
            side,
            budget,
            sandbox,
        }
    };
    [
        make("server", Sandbox::with_budget),
        make("game", Sandbox::for_game),
    ]
}

impl State {
    /// `code` on a full budget; what it failed with.
    fn fails(&self, code: &str) -> String {
        self.budget.store(BUDGET, Ordering::Relaxed);
        let run = || self.sandbox.exec(code.as_bytes(), "@hud/server.pluto");
        match bounded(&format!("{}: {code}", self.side), run) {
            Ok(()) => panic!("{}: it ended: {code}", self.side),
            Err(error) => error.to_string(),
        }
    }
}

#[test]
fn memory_stops_at_the_limit_and_comes_back() {
    let _alone = alone();
    let before = romevi_pluto::cpp_heap_blocks();
    for state in states() {
        for code in [
            "local t = {} for i = 1, math.huge do t[i] = ('x'):rep(1000) .. i end",
            "local s = ('x'):rep(1 << 30)",
            "local t = range(1, 1000000000)",
            "local t = {} t.a = t t.b = t local c = table.clone(t)",
        ] {
            let error = state.fails(code);
            let limits = ["memory", "resource instruction limit"];
            assert!(
                limits.iter().any(|limit| error.contains(limit)),
                "{}: {code}: {error}",
                state.side
            );
        }
        state.sandbox.lua.gc_collect().unwrap();
        state.sandbox.lua.gc_collect().unwrap();
        // What a state with nothing in it holds is far below this.
        const EMPTY: usize = 1 << 20;
        let used = state.sandbox.lua.used_memory();
        assert!(used < EMPTY, "{}: {used} bytes left", state.side);
    }
    assert_eq!(romevi_pluto::cpp_heap_blocks(), before);
}

#[test]
fn a_loop_stops_wherever_it_is_and_nothing_catches_the_limit() {
    let _alone = alone();
    let endless = [
        "while true do end",
        "repeat continue until false",
        "class Spin function run() while true do end end end new Spin():run()",
        "(|x| -> do while true do end end)(1)",
        "switch 1 do case 1: while true do end end",
        "coroutine.wrap(function() while true do end end)()",
        "coroutine.xresume(coroutine.create(function() while true do end end))",
        "table.sort({ 3, 2, 1 }, function() while true do end end)",
        "local t = { f = function() while true do end end } local x = t?.f() ?? 1",
        "local function f(a = (function() while true do end end)()) end f()",
        "while true do pcall(function() while true do end end) end",
        "while true do xpcall(function() while true do end end, print) end",
        "while true do coroutine.resume(coroutine.create(function() while true do end end)) end",
        "while true do local co <close> = setmetatable({}, { __close = function() while true do end end }) end",
    ];
    for state in states() {
        for code in endless {
            let error = state.fails(code);
            assert!(
                error.contains("resource instruction limit"),
                "{}: {code}: {error}",
                state.side
            );
        }
    }
}

/// The limit crosses a library function that calls back, given one that never ends.
fn crosses(name: &str, call: &str) {
    let _alone = alone();
    for state in states() {
        let error = state.fails(&format!(
            "local function f() while true do end end while true do {call} end"
        ));
        assert!(
            error.contains("resource instruction limit"),
            "{}: {name}: {error}",
            state.side
        );
    }
}

/// A test for each library function that calls back, and their names.
macro_rules! calls_back {
    ($($test:ident: $name:literal, $call:literal;)*) => {
        const CALLS_BACK: &[&str] = &[$($name),*];
        mod the_limit_crosses {
            $(#[test]
            fn $test() {
                super::crosses($name, $call);
            })*
        }
    };
}

// A function on the lists that calls back and is not here fails the test below them.
calls_back! {
    table_checkall: "table.checkall", "table.checkall({ 1 }, f)";
    table_filter: "table.filter", "table.filter({ 1 }, f)";
    table_filtered: "table.filtered", "table.filtered({ 1 }, f)";
    table_find: "table.find", "table.find({ 1 }, f)";
    table_findindex: "table.findindex", "table.findindex({ 1 }, f)";
    table_findkey: "table.findkey", "table.findkey({ 1 }, f)";
    table_foreach: "table.foreach", "table.foreach({ 1 }, f)";
    table_map: "table.map", "table.map({ 1 }, f)";
    table_mapped: "table.mapped", "table.mapped({ 1 }, f)";
    table_reduce: "table.reduce", "table.reduce({ 1 }, f)";
    table_sort: "table.sort", "table.sort({ 2, 1 }, f)";
    table_sorted: "table.sorted", "table.sorted({ 2, 1 }, f)";
    string_gsub: "string.gsub", "string.gsub('a', 'a', f)";
    pcall: "pcall", "pcall(f)";
    xpcall: "xpcall", "xpcall(f, f)";
    coroutine_create: "coroutine.create", "coroutine.resume(coroutine.create(f))";
    coroutine_wrap: "coroutine.wrap", "coroutine.wrap(f)()";
}

/// Every other function is given one that notes it was called, in each place.
#[test]
fn no_other_library_function_calls_back() {
    let _alone = alone();
    for state in states() {
        let globals = match state.side {
            "game" => romevi_script::surface::baseline_game().unwrap(),
            _ => romevi_script::surface::baseline_server().unwrap(),
        };
        for name in globals.into_iter().map(|global| global.name) {
            if CALLS_BACK.contains(&name.as_str()) {
                continue;
            }
            state.budget.store(BUDGET, Ordering::Relaxed);
            let probe = format!(
                "if type({name}) ~= 'function' then return false end
                 local called = false
                 local function f() called = true return 1 end
                 for _, first in ipairs({{ {{ 2, 1 }}, 'aa', 1, f }}) do
                     pcall({name}, first, f)
                     pcall({name}, first, 1, f)
                     pcall({name}, first, 'a', f)
                 end
                 pcall({name}, f)
                 return called"
            );
            let run = || state.sandbox.lua.load(probe).eval::<bool>().unwrap();
            let called = bounded(&format!("{}: {name}", state.side), run);
            assert!(
                !called,
                "{}: {name} calls back: add it to calls_back!",
                state.side
            );
        }
    }
}

/// What Lua runs with the instruction hook off: a message handler for the limit's own error, and a
/// finalizer. Neither may loop there.
#[test]
fn nothing_of_a_script_runs_where_the_hook_is_off() {
    let _alone = alone();
    let spin = "function() while true do end end";
    for state in states() {
        let error = state.fails(&format!("xpcall({spin}, {spin})"));
        assert!(error.contains("resource instruction limit"), "{error}");
        // A handler still hears of every other error, with its arguments and results.
        let heard = "local ok, why, more = xpcall(function(a) error('x' .. a, 0) end,
                function(why) return why .. '!' end, 1)
            assert(not ok and why == 'x1!' and more == nil)
            assert(select('#', xpcall(function(...) return ... end, print, 1, nil)) == 3)
            assert(not pcall(xpcall, print))";
        state.budget.store(BUDGET, Ordering::Relaxed);
        let code = format!(
            "{heard}
            local meta = {{ __gc = {spin}, __index = {{ a = 1 }} }}
            local t = setmetatable({{}}, meta)
            assert(t.a == 1 and getmetatable(t) == meta and meta.__gc)
            assert(getmetatable(setmetatable(t, nil)) == nil)
            local class Loud function __gc() while true do end end end
            local loud = new Loud()
            for i = 1, 100 do setmetatable({{}}, meta) end
            local shut = setmetatable({{}}, {{ __metatable = 'no' }})
            assert(not pcall(setmetatable, shut, meta) and meta.__gc)
            assert(not pcall(setmetatable, 1, meta) and not pcall(setmetatable, {{}}))"
        );
        let run = || {
            state
                .sandbox
                .exec(code.as_bytes(), "@hud/server.pluto")
                .unwrap();
            state.sandbox.lua.gc_collect().unwrap();
            state.sandbox.lua.gc_collect().unwrap();
            // Closing a state calls what finalizers are left.
            drop(state);
        };
        bounded("a finalizer", run);
    }
}

/// `string.fromhex` that runs out of memory fails inside the limit and leaves nothing behind.
#[test]
fn fromhex_at_the_memory_limit_leaves_nothing_behind() {
    let _alone = alone();
    let sandbox = Sandbox::scratch(false).unwrap();
    let before = romevi_pluto::cpp_heap_blocks();
    for _ in 0..20 {
        let code = "local text = ('41'):rep(5 << 20) return #string.fromhex(text)";
        let error = sandbox.lua.load(code).exec().unwrap_err();
        assert!(error.to_string().contains("not enough memory"), "{error}");
    }
    assert_eq!(romevi_pluto::cpp_heap_blocks(), before);
    let hello: String = sandbox
        .lua
        .load("return string.fromhex('6869')")
        .eval()
        .unwrap();
    assert_eq!(hello, "hi");
}

#[test]
fn in_a_game_no_pattern_or_text_holds_one_call() {
    let _alone = alone();
    let [_, game] = states();
    for code in [
        "string.find(('a'):rep(20000), 'a*a*a*b')",
        "string.match(('a'):rep(20000), 'a*a*a*b')",
        "for _ in string.gmatch(('a'):rep(20000), 'a*a*a*b') do end",
        "string.gsub(('a'):rep(20000), 'a*a*a*b', '')",
        "string.rfind(('a'):rep(20000), 'a*a*a*b')",
        "while true do string.replace(('a'):rep(100000), 'b', 'c') end",
    ] {
        let error = game.fails(code);
        assert!(
            error.contains("resource instruction limit"),
            "{code}: {error}"
        );
    }
}

/// Failures leave nothing on the C++ heap, which no limit of the state covers.
#[test]
fn failures_leave_nothing_on_the_cpp_heap() {
    /// How often each is done.
    const TIMES: usize = 2000;
    /// Off Windows the parser may keep some blocks when it raises: at most this many each time.
    const PARSER_BLOCKS: i64 = 64;
    let _alone = alone();
    let state = Sandbox::scratch(false).unwrap().lua;
    let growth = |code: &str, compile: bool| {
        // The parser keeps some of its text in the state's own objects, freed as they are collected.
        let blocks = || {
            state.gc_collect().unwrap();
            state.gc_collect().unwrap();
            romevi_pluto::cpp_heap_blocks()
        };
        let before = blocks();
        for _ in 0..TIMES {
            let chunk = state.load(code).set_name("@hud/server.pluto");
            if compile {
                assert!(chunk.into_function().is_err(), "it compiles: {code}");
            } else {
                assert!(chunk.exec().is_err(), "it runs: {code}");
            }
        }
        blocks() - before
    };
    for code in [
        "local a = = 1",
        "class Car function f() local = end end",
        "switch 1 do case 1: local = end",
        "return new(1)",
        "enum Kind begin 1 end",
    ] {
        let left = growth(code, true);
        let allowed = if cfg!(windows) {
            0
        } else {
            PARSER_BLOCKS * TIMES as i64
        };
        println!("{left} blocks left by {TIMES} of: {code}");
        assert!(left <= allowed, "{left} blocks left: {code}");
    }
    let long = "('x'):rep(300)";
    for call in [
        "replace({s}, 'x', {})",
        "strip({s}, {})",
        "lstrip({s}, {})",
        "rstrip({s}, {})",
        "truncate({s}, {})",
        "formatint({s}, {})",
        "split({s}, {})",
        "partition({s}, {})",
        "contains({s}, {})",
        "fromhex({})",
        "rfind({s}, {})",
    ] {
        let code = format!("string.{}", call.replace("{s}", long));
        assert_eq!(growth(&code, false), 0, "{code}");
    }
    let versions = format!("compareversions({long}, {{}})");
    assert_eq!(growth(&versions, false), 0, "{versions}");
}
