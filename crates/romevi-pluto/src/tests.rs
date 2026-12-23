// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The tests run one at a time: the C++ block count is the whole process's.
use super::*;
use std::sync::Mutex;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A state with the libraries a resource gets (`romevi-script` makes the real ones).
fn state() -> mlua::Lua {
    let libs = mlua::StdLib::TABLE
        | mlua::StdLib::STRING
        | mlua::StdLib::MATH
        | mlua::StdLib::UTF8
        | mlua::StdLib::COROUTINE
        | mlua::StdLib::OS;
    mlua::Lua::new_with(libs, mlua::LuaOptions::new()).unwrap()
}

#[test]
fn a_state_runs_pluto_of_this_version() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lua = state();
    let (version, pluto): (String, String) = lua.load("return _VERSION, _PVERSION").eval().unwrap();
    assert_eq!(version, "Lua 5.5");
    assert_eq!(pluto, format!("Pluto {PLUTO_VERSION}"));
    // Pluto's syntax, and plain tables without a metatable.
    let sum: i64 = lua
        .load("local a = 1 a += 2 local f = |x| -> x * 2 return f(a) + (getmetatable({}) == nil and 1 or 0)")
        .eval()
        .unwrap();
    assert_eq!(sum, 7);
}

#[test]
fn compatible_mode_turns_the_keywords_into_names_and_back() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lua = state();
    // Reading a global called `class` that the chunk did not declare is not Pluto.
    let reads = "return class";
    lua.globals().set("class", 1).unwrap();
    assert!(lua.load(reads).into_function().is_err());
    set_compatible(&lua, true).unwrap();
    assert_eq!(lua.load(reads).eval::<i64>().unwrap(), 1);
    set_compatible(&lua, false).unwrap();
    assert!(lua.load(reads).into_function().is_err());
}

#[test]
fn mlua_s_own_constructor_opens_the_stand_ins() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    // Every library mlua may open safely: `io` and `package` are the shim's stand-ins.
    #[allow(clippy::disallowed_methods)]
    let lua = mlua::Lua::new();
    let empty: bool = lua
        .load("return next(io) == nil and type(package) == 'table' and require == nil")
        .eval()
        .unwrap();
    assert!(empty);
    // The libraries left out are not there, also not at compile time.
    assert!(
        lua.load("return json, crypto, http, socket, ffi")
            .eval::<mlua::MultiValue>()
            .unwrap()
            .iter()
            .all(|value| value.is_nil())
    );
    let compile_time = lua
        .load("return $crypto.joaat('x')")
        .into_function()
        .unwrap_err();
    assert!(compile_time.to_string().contains("joaat"), "{compile_time}");
}

#[test]
fn the_block_counter_counts_pluto_s_cpp_heap() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lua = state();
    let before = cpp_heap_blocks();
    // Compiling uses the C++ heap and gives it all back.
    lua.load("local t = {} for i = 1, 10 do t[i] = $\"{i}\" end return t")
        .into_function()
        .unwrap();
    assert_eq!(cpp_heap_blocks(), before);
    // `dumpvar` (which no resource has) works in a C++ string the state frees when it collects.
    lua.gc_stop();
    lua.load("dumpvar({ ('x'):rep(200) })").exec().unwrap();
    assert!(cpp_heap_blocks() > before);
    lua.gc_collect().unwrap();
    lua.gc_collect().unwrap();
    assert_eq!(cpp_heap_blocks(), before);
}

#[test]
fn every_library_pluto_preloads_has_a_stand_in() {
    let header = include_str!("../pluto/lualib.h");
    let shim = include_str!("../shim/romevi_pluto.cpp");
    let declared: Vec<&str> = header
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("extern const PreloadedLibrary preloaded_")
        })
        .map(|rest| rest.trim_end_matches(';'))
        .collect();
    assert!(declared.len() >= 20, "{declared:?}");
    for library in declared {
        assert!(
            shim.contains(&format!("STAND_IN({library},")),
            "Pluto preloads `{library}`: give it a stand-in in the shim (and leave its file out) or keep it after an audit"
        );
    }
}

#[test]
fn in_searches_strings_and_tables_as_pluto_does() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    search_in_linear_time();
    let lua = state();
    let checks = "assert('b' in 'abc' and '' in 'abc' and '' in '' and not ('d' in 'abc'))
        assert('a\\0b' in 'xa\\0by' and not ('abc' in 'ab'))
        assert('a' in { 'a' } and not ('b' in { 'a' }) and 2 in { x = 2 })
        assert(not pcall(function() return 'a' in 1 end))";
    lua.load(checks).exec().unwrap();
}

#[test]
fn every_value_of_an_interpolated_string_goes_through_tostring() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lua = state();
    let checks = r#"assert($"{nil} x" == 'nil x')
        assert($"x {nil}" == 'x nil')
        assert($"{nil}{true}{nil}" == 'niltruenil')
        assert($'{false}, {1}' == 'false, 1')
        assert(type($"{1}") == 'string')
        local named = setmetatable({}, { __tostring = || -> 'named' })
        assert($"{named}" == 'named' and $"{named} x" == 'named x')
        assert($"{$"{nil}!"}?" == 'nil!?')
        assert($"no value" == 'no value')"#;
    lua.load(checks).exec().unwrap();
}

#[test]
fn a_keyword_is_a_field_after_safe_navigation_without_a_warning() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lua = state();
    let warnings = std::sync::Arc::new(Mutex::new(String::new()));
    let heard = std::sync::Arc::clone(&warnings);
    lua.set_warning_function(move |_, text, _| {
        heard.lock().unwrap().push_str(text);
        Ok(())
    });
    // `class` is still a keyword after `x?.class`: the class below compiles.
    let checks = "local x = { class = 1, new = { enum = 2 }, switch = || -> 3 }
        assert(x?.class == 1 and x.class == 1 and x?.new?.enum == 2 and x?:switch() == 3)
        local none
        assert(none?.class == nil)
        class Point
            y = 4
        end
        assert(new Point().y == 4)";
    lua.load(checks).exec().unwrap();
    assert_eq!(*warnings.lock().unwrap(), "");
    // A variable of that name still warns, so the warnings are on.
    lua.load("local class = 1 return class").exec().unwrap();
    assert!(warnings.lock().unwrap().contains("non-portable name"));
}

#[test]
fn a_compiled_file_is_the_function_its_source_gives() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let source = "local first, second = ...
        shared = (shared ?? 0) + first
        class Point
            x = 7
        end
        local long = ('text'):rep(3) .. [[ a constant longer than the forty bytes of a short string ]]
        return function() return shared, second, new Point().x, #long, 0.5, math.maxinteger end";
    let compiled = Compiled::new(source, "=api/test.lua").unwrap();
    // Many states, in either mode, each with globals of its own.
    for compatible in [false, true, false] {
        let lua = state();
        set_compatible(&lua, compatible).unwrap();
        lua.gc_stop();
        let of = |function: mlua::Function| {
            let inner: mlua::Function = function.call((2, "b")).unwrap();
            lua.gc_collect().unwrap();
            inner.call::<(i64, String, i64, i64, f64, i64)>(()).unwrap()
        };
        let (shared, second, x, length, half, most) = of(compiled.function(&lua).unwrap());
        assert_eq!((shared, second.as_str(), x), (2, "b", 7));
        assert_eq!((half, most), (0.5, i64::MAX));
        assert!(length > 40);
        // A second one in the same state sees the first one's global.
        assert_eq!(of(compiled.function(&lua).unwrap()).0, 4);
        assert_eq!(lua.globals().get::<i64>("shared").unwrap(), 4);
    }
    assert!(Compiled::new("local x = = 1", "=api/test.lua").is_err());
}

#[test]
fn an_error_in_a_compiled_file_names_its_file_and_line() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let source = "local nothing\n\nreturn nothing.field";
    let compiled = Compiled::new(source, "=api/test.lua").unwrap();
    let lua = state();
    let text = lua.load(source).set_name("=api/test.lua").exec();
    let loaded = compiled.function(&lua).unwrap().call::<()>(());
    let message = |result: mlua::Result<()>| {
        let error = result.unwrap_err().to_string();
        error.lines().next().unwrap().to_owned()
    };
    let loaded = message(loaded);
    assert_eq!(loaded, message(text));
    assert!(
        loaded.contains("api/test.lua:3:") && loaded.contains("'nothing'"),
        "{loaded}"
    );
}

#[test]
fn a_state_still_refuses_bytecode() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let lua = state();
    // A compiled file was loaded there before: that opens nothing to a script.
    let compiled = Compiled::new("return 1", "=api/test.lua").unwrap();
    assert_eq!(compiled.function(&lua).unwrap().call::<i64>(()).unwrap(), 1);
    let chunk = lua.load("return 1").into_function().unwrap().dump(false);
    assert!(chunk.starts_with(b"\x1bLua"));
    for mode in [mlua::ChunkMode::Binary, mlua::ChunkMode::Text] {
        assert!(lua.load(&chunk[..]).set_mode(mode).into_function().is_err());
    }
}
