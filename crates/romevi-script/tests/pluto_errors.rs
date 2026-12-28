// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Errors, coroutines and values between Pluto and Rust.
use romevi_script::{Runtime, Sandbox, from_lua, mlua};
use romevi_session::resource::{ResourceInfo, cache::CachedResource};
use serde_json::json;

fn state() -> mlua::Lua {
    Sandbox::scratch(false).unwrap().lua
}

fn started(files: &[(&str, &str)]) -> Result<Runtime, String> {
    let bundle = CachedResource {
        info: ResourceInfo {
            name: "hud".into(),
            version_hash: String::new(),
        },
        files: files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
            .collect(),
    };
    let mut runtime = Runtime::new();
    match runtime.start(&bundle) {
        Ok(()) => Ok(runtime),
        Err(error) => Err(romevi_script::describe_failure("hud", &error)),
    }
}

#[test]
fn errors_cross_rust_and_scripts_both_ways() {
    let lua = state();
    let globals = lua.globals();
    let call = lua
        .create_function(|_, f: mlua::Function| f.call::<mlua::Value>(()))
        .unwrap();
    globals.set("call", call).unwrap();
    let refuse = lua
        .create_function(|_, ()| Err::<(), _>(mlua::Error::runtime("refused by Rust")))
        .unwrap();
    globals.set("refuse", refuse).unwrap();
    // A script's error under Rust under a script: the message and the traceback arrive.
    let error = lua
        .load("local function deep() error('too deep') end call(deep)")
        .set_name("@hud/server.lua")
        .exec()
        .unwrap_err()
        .to_string();
    assert!(error.contains("hud/server.lua:1: too deep"), "{error}");
    assert!(error.contains("stack traceback"), "{error}");
    lua.load(
        "local ok, why = pcall(refuse) assert(not ok and tostring(why):find('refused by Rust'))
         local thrown = { code = 7 }
         local ok, back = pcall(error, thrown) assert(not ok and back == thrown)
         local ok, back = pcall(call, function() error(thrown) end) assert(not ok)",
    )
    .exec()
    .unwrap();
}

#[test]
fn a_panic_in_a_callback_does_not_cross_the_interpreter() {
    let lua = state();
    let panics = lua
        .create_function(|_, ()| -> mlua::Result<()> { panic!("a bug in a callback") })
        .unwrap();
    lua.globals().set("panics", panics).unwrap();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    // mlua carries it over Pluto's frames as an error and raises it again here, in Rust.
    let run = || lua.load("panics()").exec();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    std::panic::set_hook(hook);
    assert!(!matches!(result, Ok(Ok(()))));
    assert_eq!(lua.load("return 1 + 1").eval::<i64>().unwrap(), 2);
}

#[test]
fn failures_are_told_with_the_file_the_line_and_the_way_out() {
    let fails = |script: &str| {
        let files = [
            ("manifest.toml", "scripts = ['server.lua']"),
            ("server.lua", script),
        ];
        started(&files).err().expect("it fails")
    };
    let syntax = fails("local a = 1\nlocal b = = 2");
    assert_eq!(
        syntax,
        "server.lua line 2: this is not valid Pluto: unexpected symbol near '='"
    );
    let keyword = fails("return new(1)");
    assert!(
        keyword.ends_with(
            "'new' is a keyword of Pluto: rename it, or put compatible_mode = true in the manifest \
             to write this resource as plain Lua"
        ),
        "{keyword}"
    );
    let method = fails("local t = {}\nt:insert(1)");
    assert_eq!(
        method,
        "server.lua line 2: attempt to call a nil value (method 'insert'); ROME VI's tables \
         have no methods: write table.insert(t, ...)"
    );
    let memory = fails("local s = ('x'):rep(1 << 30)");
    assert!(
        memory.contains("16 MiB") || memory.contains("memory"),
        "{memory}"
    );
    let limit = fails("while true do end");
    assert!(limit.contains("(100,000 instructions)"), "{limit}");
    // In compatible mode the same words are names, and Pluto's statement says what to write.
    let plain = started(&[
        (
            "manifest.toml",
            "compatible_mode = true\nscripts = ['server.lua']",
        ),
        ("server.lua", "class Car end"),
    ]);
    let plain = plain.err().expect("it fails");
    assert!(plain.contains("write pluto_class"), "{plain}");
}

#[test]
fn coroutines_work_as_before() {
    let lua = state();
    lua.load(
        "local co = coroutine.create(function(a)
             local ok, b = pcall(function() return coroutine.yield(a + 1) end)
             return ok, b
         end)
         assert(select(2, coroutine.resume(co, 1)) == 2)
         local _, ok, b = coroutine.resume(co, 'x') assert(ok and b == 'x')
         local closed = false
         local held = coroutine.create(function()
             local x <close> = setmetatable({}, { __close = function() closed = true end })
             coroutine.yield()
         end)
         coroutine.resume(held) assert(coroutine.close(held) and closed)
         assert(coroutine.wrap(function() return coroutine.isyieldable() end)())
         assert(select(2, coroutine.running()) == true)",
    )
    .exec()
    .unwrap();
    // A yield cannot cross a call from Rust, and says so.
    let call = lua
        .create_function(|_, f: mlua::Function| f.call::<mlua::Value>(()))
        .unwrap();
    lua.globals().set("call", call).unwrap();
    let error = lua
        .load("local co = coroutine.create(function() call(coroutine.yield) end) assert(coroutine.resume(co))")
        .exec()
        .unwrap_err();
    assert!(error.to_string().contains("yield"), "{error}");
}

#[test]
fn values_reach_rust_whole_and_a_list_with_a_gap_is_refused() {
    let lua = state();
    let read = |code: &str| {
        let value: mlua::Value = lua.load(format!("return {code}")).eval().unwrap();
        from_lua::<serde_json::Value>(&lua, value)
    };
    for (code, expected) in [
        ("{ 1, 2, { 3 } }", json!([1, 2, [3]])),
        ("{ a = { b = 'x' } }", json!({"a": {"b": "x"}})),
        ("1 << 53", json!(9_007_199_254_740_992_i64)),
        ("0.1 + 0.2", json!(0.1 + 0.2)),
        ("'a\\0b'", json!("a\0b")),
        (
            "(function() local x, y = 1, 2 return { x = x, y = y } end)()",
            json!({"x": 1, "y": 2}),
        ),
    ] {
        assert_eq!(read(code).unwrap(), expected, "{code}");
    }
    for (code, words) in [
        ("{ 1, nil, 3 }", "no value at 2, but one at 3"),
        ("{ items = { nil, 5 } }", "no value at 1, but one at 2"),
    ] {
        let error = read(code).unwrap_err().to_string();
        assert!(error.contains(words), "{code}: {error}");
    }
    // A nil at the end is not a gap: the list ends before it.
    assert_eq!(read("{ 1, 2, nil }").unwrap(), json!([1, 2]));
}

/// A nil among the arguments keeps its place, also the last one: the count is what crosses.
#[test]
fn a_nil_argument_arrives_in_its_place() {
    let provider =
        "Resource.Export('Count', function(...) return select('#', ...), (select(3, ...)) end)";
    let runtime = started(&[
        ("manifest.toml", "scripts = ['server.lua']"),
        (
            "server.lua",
            &format!(
                "{provider}
                 local count, third = Resource.Import(Resource.Name).Count(1, nil, 3, nil)
                 assert(count == 4 and third == 3, tostring(count))
                 Thread.Create(function(...) assert(select('#', ...) == 3) end, 1, nil, nil)
                 local packed = table.pack(1, nil, 3)
                 assert(packed.n == 3 and select('#', table.unpack(packed, 1, packed.n)) == 3)"
            ),
        ),
    ]);
    if let Err(error) = runtime {
        panic!("{error}");
    }
}

#[test]
fn an_api_that_takes_a_list_refuses_one_with_a_gap() {
    for call in [
        "Promise.All({ 1, nil, 3 })",
        "Promise.First({ 1, nil, 3 })",
        "Promise.Map({ 1, nil, 3 }, print)",
    ] {
        let files = [
            ("manifest.toml", "scripts = ['server.lua']"),
            ("server.lua", call),
        ];
        let error = started(&files).err().expect("it is refused");
        assert!(error.contains("a list has no gaps"), "{call}: {error}");
    }
}
