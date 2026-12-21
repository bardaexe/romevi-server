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
    let _one = ONE_AT_A_TIME.lock().unwrap();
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
    let _one = ONE_AT_A_TIME.lock().unwrap();
    let lua = state();
    // Reading a global called `class` that the chunk did not declare is not Pluto.
    let reads = "class = 1 return class";
    assert!(lua.load(reads).into_function().is_err());
    set_compatible(&lua, true).unwrap();
    assert_eq!(lua.load(reads).eval::<i64>().unwrap(), 1);
    set_compatible(&lua, false).unwrap();
    assert!(lua.load(reads).into_function().is_err());
}

#[test]
fn mlua_s_own_constructor_opens_the_stand_ins() {
    let _one = ONE_AT_A_TIME.lock().unwrap();
    // Every library mlua may open safely: `io` and `package` are the shim's stand-ins.
    #[allow(clippy::disallowed_methods)]
    let lua = mlua::Lua::new();
    let empty: bool = lua
        .load("return next(io) == nil and type(package) == 'table' and require == nil")
        .eval()
        .unwrap();
    assert!(empty);
    // The libraries left out are not there, also not at compile time.
    assert!(lua.load("return json, crypto, http, socket, ffi").eval::<mlua::MultiValue>().unwrap().iter().all(|value| value.is_nil()));
    let compile_time = lua.load("return $crypto.joaat('x')").into_function().unwrap_err();
    assert!(compile_time.to_string().contains("joaat"), "{compile_time}");
}

#[test]
fn the_block_counter_counts_pluto_s_cpp_heap() {
    let _one = ONE_AT_A_TIME.lock().unwrap();
    let lua = state();
    let before = cpp_heap_blocks();
    // Compiling uses the C++ heap and gives it all back.
    lua.load("local t = {} for i = 1, 10 do t[i] = $\"{i}\" end return t")
        .into_function()
        .unwrap();
    assert_eq!(cpp_heap_blocks(), before);
    // Pluto's own `string.replace` keeps a long C++ string when it raises under longjmp: the
    // reason ROME VI replaces it, and here the proof that the counter sees the C++ heap.
    let failed = lua
        .load("return pcall(string.replace, ('x'):rep(200), 'x', {})")
        .eval::<bool>()
        .unwrap();
    assert!(!failed);
    assert!(cpp_heap_blocks() > before);
}

#[test]
fn every_library_pluto_preloads_has_a_stand_in() {
    let header = include_str!("../pluto/lualib.h");
    let shim = include_str!("../shim/romevi_pluto.cpp");
    let declared: Vec<&str> = header
        .lines()
        .filter_map(|line| line.trim().strip_prefix("extern const PreloadedLibrary preloaded_"))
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
