// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Lua state every resource runs in: Lua 5.4 with its safe libraries only, a memory limit,
//! and an instruction budget no script can get around.
use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Thread, VmState};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// The memory one resource's Lua state may use.
pub const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
/// The Lua instructions one run of a thread (one resume) may execute.
pub const INSTRUCTIONS: usize = 100_000;

/// The budget is charged this many instructions at a time; a counter below it is spent.
const STEP: usize = 1000;

/// The byte order mark a Windows editor may begin a UTF-8 file with. Lua reads it as a symbol
/// it does not know, so it is left out of a script's text.
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// A script file's text as Lua compiles it: without a byte order mark at its start.
pub fn script_text(source: &[u8]) -> &[u8] {
    source.strip_prefix(UTF8_BOM).unwrap_or(source)
}

/// What a run that used its whole budget fails with. `ingame/mod.rs`, `failure.rs`,
/// `manifest/` and `classes/exports.rs` look for these words.
const LIMIT: &str = "resource instruction limit";

/// The globals of Lua's base library a resource must not have: they load code, or reach the
/// collector.
const REMOVED: [&str; 8] = [
    "io",
    "debug",
    "package",
    "require",
    "dofile",
    "loadfile",
    "load",
    "collectgarbage",
];

/// Where the API's own code finds an `xpcall` and a `setmetatable` for its own handlers and
/// metatables (`P.xpcall`, `P.setmetatable`): with only the checks they need, so that a promise
/// costs a script about what it always did. Scripts cannot reach the registry.
pub(crate) const API_XPCALL: &str = "romevi.api.xpcall";
pub(crate) const API_SETMETATABLE: &str = "romevi.api.setmetatable";

/// Once a run is out of instructions, a script must not catch that and go on. The hook raises
/// an error wherever the script is (a forced yield is lost where Lua cannot yield, inside a
/// callback of a C function such as `table.sort`'s comparator, and the loop would go on), and
/// these wrappers take over from anything that catches errors: while the budget is spent they
/// yield the coroutine where it can yield, else raise the error again, so the run unwinds to
/// the host whatever the script wrapped around it.
///
/// Two things of a script Lua runs without the hook, so neither is left to it: the message handler
/// of the limit's own error, which `xpcall` does not call, and finalizers, which `setmetatable`
/// leaves out (Lua looks for `__gc` at that moment only; the field stays in the metatable).
const GUARDS: &str = r#"
local spent, error, isyieldable, yield, pcall, xpcall, resume, close, wrap = ...
local type, select, rawget, rawset, setmetatable, getmetatable =
    type, select, rawget, rawset, setmetatable, getmetatable
local function guard(...)
    if spent() then
        if isyieldable() then yield() end
        error('resource instruction limit', 0)
    end
    return ...
end
_G.pcall = function(...) return guard(pcall(...)) end
_G.xpcall = function(f, handler, ...)
    if type(handler) ~= 'function' then return guard(xpcall(f, handler, ...)) end
    local function handle(...)
        if spent() then return (...) end
        return handler(...)
    end
    return guard(xpcall(f, handle, ...))
end
-- Every other call: Lua's own errors, and a `__gc` that Lua does not get to see.
local function setAny(t, count, meta)
    if type(t) ~= 'table' then
        error("bad argument #1 to 'setmetatable' (table expected, got " .. (t == nil and 'no value' or type(t)) .. ')', 3)
    end
    if count == 0 or meta ~= nil and type(meta) ~= 'table' then
        error("bad argument #2 to 'setmetatable' (nil or table expected)", 3)
    end
    local finalizer = meta and rawget(meta, '__gc')
    if finalizer ~= nil then rawset(meta, '__gc', nil) end
    local ok, result = pcall(setmetatable, t, meta)
    if finalizer ~= nil then rawset(meta, '__gc', finalizer) end
    -- Only a protected metatable is left to refuse.
    if not ok then error(result, 3) end
    return result
end
_G.setmetatable = function(t, ...)
    local meta = ...
    -- The usual call, in as few steps as can be: a list or an object, and a plain metatable.
    if type(t) == 'table' and type(meta) == 'table' and rawget(meta, '__gc') == nil
        and getmetatable(t) == nil then
        return setmetatable(t, meta)
    end
    local result = setAny(t, select('#', ...), meta)
    return result
end
coroutine.resume = function(...) return guard(resume(...)) end
coroutine.close = function(...) return guard(close(...)) end
coroutine.wrap = function(...)
    local wrapped = wrap(...)
    return function(...) return guard(wrapped(...)) end
end
-- The API's own two, with `__gc` left out as well.
return function(...) return guard(xpcall(...)) end, function(t, meta)
    if rawget(meta, '__gc') ~= nil then rawset(meta, '__gc', nil) end
    return setmetatable(t, meta)
end
"#;

#[derive(Clone)]
pub struct Sandbox {
    pub lua: Lua,
    /// What is left of the current run's instructions; shared by every resource of a runtime.
    budget: Arc<AtomicUsize>,
    /// Set in a player's game only ([`Sandbox::for_game`]): the state ran out of memory.
    exhausted: Option<Arc<AtomicBool>>,
    /// How long its threads have run in all.
    busy: Arc<super::busy::Busy>,
}

impl Sandbox {
    /// A sandbox on an instruction budget of its own.
    pub fn new() -> mlua::Result<Self> {
        Self::with_budget(Arc::new(AtomicUsize::new(INSTRUCTIONS)))
    }

    /// The sandbox of a server resource, charging `budget`.
    pub fn with_budget(budget: Arc<AtomicUsize>) -> mlua::Result<Self> {
        let libs = StdLib::TABLE
            | StdLib::STRING
            | StdLib::MATH
            | StdLib::UTF8
            | StdLib::COROUTINE
            | StdLib::OS;
        let lua = Lua::new_with(libs, LuaOptions::new())?;
        lua.set_memory_limit(MEMORY_LIMIT)?;
        let globals = lua.globals();

        // `os` keeps the clock and nothing that reaches the machine.
        let os: mlua::Table = globals.get("os")?;
        let clock = lua.create_table()?;
        for name in ["time", "clock", "date", "difftime"] {
            clock.set(name, os.get::<mlua::Function>(name)?)?;
        }
        globals.set("os", clock)?;
        for name in REMOVED {
            globals.set(name, mlua::Nil)?;
        }
        let string: mlua::Table = globals.get("string")?;
        string.set("dump", mlua::Nil)?;

        super::loops::install(&lua, &budget)?;
        let counter = Arc::clone(&budget);
        let spent = lua.create_function(move |_, ()| Ok(counter.load(Ordering::Relaxed) < STEP))?;
        let coroutine: mlua::Table = globals.get("coroutine")?;
        let guards = lua.load(GUARDS).set_name("=api/sandbox");
        let (api_xpcall, api_setmetatable) = guards.call::<(mlua::Function, mlua::Function)>((
            spent,
            globals.get::<mlua::Function>("error")?,
            coroutine.get::<mlua::Function>("isyieldable")?,
            coroutine.get::<mlua::Function>("yield")?,
            globals.get::<mlua::Function>("pcall")?,
            globals.get::<mlua::Function>("xpcall")?,
            coroutine.get::<mlua::Function>("resume")?,
            coroutine.get::<mlua::Function>("close")?,
            coroutine.get::<mlua::Function>("wrap")?,
        ))?;
        lua.set_named_registry_value(API_XPCALL, api_xpcall)?;
        lua.set_named_registry_value(API_SETMETATABLE, api_setmetatable)?;

        // Every thread made afterwards, and every coroutine those make, inherits the hook.
        let counter = Arc::clone(&budget);
        lua.set_global_hook(
            HookTriggers::new().every_nth_instruction(STEP as u32),
            move |_, _| {
                let charged = counter
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                        left.checked_sub(STEP)
                    })
                    .is_ok();
                if charged {
                    Ok(VmState::Continue)
                } else {
                    Err(mlua::Error::runtime(LIMIT))
                }
            },
        )?;
        Ok(Self {
            lua,
            budget,
            exhausted: None,
            busy: Arc::default(),
        })
    }
    /// The sandbox for a server's code in a player's game. Servers are not trusted there:
    /// on top of [`Sandbox::with_budget`] it has no `os` at all; string patterns are matched by
    /// a matcher whose every step counts against the instruction budget (`crate::pattern`),
    /// so no pattern can hold the game inside one call; and running out of memory stops the
    /// thread even when the script catches the error.
    pub fn for_game(budget: Arc<AtomicUsize>) -> mlua::Result<Self> {
        let mut sandbox = Self::with_budget(budget)?;
        let lua = &sandbox.lua;
        lua.globals().set("os", mlua::Nil)?;
        crate::pattern::install(lua, &sandbox.budget)?;
        let exhausted = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&exhausted);
        // `pcall`, `xpcall`, `coroutine.resume` and `coroutine.close` hand a script the errors
        // they catch, except running out of memory: that is noted, and raised again.
        let out_of_memory = lua.create_function(move |_, error: mlua::Value| {
            let memory = match &error {
                mlua::Value::String(text) => text.as_bytes().as_ref() == b"not enough memory",
                mlua::Value::Error(error) => matches!(**error, mlua::Error::MemoryError(_)),
                _ => false,
            };
            if memory {
                seen.store(true, Ordering::Relaxed);
            }
            Ok(memory)
        })?;
        let api_xpcall = lua
            .load(
                r#"
            local out_of_memory, pcall, xpcall, resume, close, error, api_xpcall = ...
            local function check(ok, ...)
                if not ok and out_of_memory((...)) then error((...), 0) end
                return ok, ...
            end
            _G.pcall = function(...) return check(pcall(...)) end
            _G.xpcall = function(...) return check(xpcall(...)) end
            coroutine.resume = function(...) return check(resume(...)) end
            coroutine.close = function(...) return check(close(...)) end
            return function(...) return check(api_xpcall(...)) end
            "#,
            )
            .set_name("=sandbox")
            .call::<mlua::Function>((
                out_of_memory,
                lua.globals().get::<mlua::Function>("pcall")?,
                lua.globals().get::<mlua::Function>("xpcall")?,
                lua.globals()
                    .get::<mlua::Table>("coroutine")?
                    .get::<mlua::Function>("resume")?,
                lua.globals()
                    .get::<mlua::Table>("coroutine")?
                    .get::<mlua::Function>("close")?,
                lua.globals().get::<mlua::Function>("error")?,
                lua.named_registry_value::<mlua::Function>(API_XPCALL)?,
            ))?;
        lua.set_named_registry_value(API_XPCALL, api_xpcall)?;
        sandbox.exhausted = Some(exhausted);
        Ok(sandbox)
    }

    /// One run of `thread`, on a full instruction budget.
    pub fn resume(
        &self,
        thread: &Thread,
        args: mlua::MultiValue,
    ) -> mlua::Result<mlua::MultiValue> {
        self.budget.store(INSTRUCTIONS, Ordering::Relaxed);
        let result = self.busy.time(|| thread.resume::<mlua::MultiValue>(args));
        // Whatever the thread made of it (it may have caught the error), a spent budget ends it.
        if self.budget.load(Ordering::Relaxed) < STEP {
            return Err(mlua::Error::runtime(LIMIT));
        }
        if let Some(exhausted) = &self.exhausted
            && exhausted.swap(false, Ordering::Relaxed)
        {
            // The thread is not resumed again: what it held can go now.
            self.lua.gc_collect()?;
            return Err(mlua::Error::MemoryError(
                "the resource used all of its memory".to_owned(),
            ));
        }
        result
    }

    /// How long this sandbox's threads have run since it was made.
    pub fn busy(&self) -> std::time::Duration {
        self.busy.total()
    }

    /// Run `bytes` (Lua source; bytecode is refused) to the end as a new thread.
    pub fn exec(&self, bytes: &[u8], name: &str) -> mlua::Result<()> {
        let main = self.lua.create_thread(self.text_chunk(bytes, name)?)?;
        self.resume(&main, mlua::MultiValue::default())?;
        // A chunk that is still resumable stopped at a yield instead of at its end.
        match main.status() {
            mlua::ThreadStatus::Resumable => {
                Err(mlua::Error::runtime("top-level code cannot yield"))
            }
            _ => Ok(()),
        }
    }

    /// `source` compiled as Lua text under the chunk name `chunk`; precompiled chunks fail.
    fn text_chunk(&self, source: &[u8], chunk: &str) -> mlua::Result<mlua::Function> {
        let named = self.lua.load(script_text(source)).set_name(chunk);
        named.set_mode(mlua::ChunkMode::Text).into_function()
    }
}

/// Give the API's code its own `xpcall` and `setmetatable` ([`API_XPCALL`]).
pub(crate) fn give_api_functions(lua: &Lua, primitives: &mlua::Table) -> mlua::Result<()> {
    let xpcall: mlua::Function = lua.named_registry_value(API_XPCALL)?;
    let setmetatable: mlua::Function = lua.named_registry_value(API_SETMETATABLE)?;
    primitives.set("xpcall", xpcall)?;
    primitives.set("setmetatable", setmetatable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    /// How long a case may take: far more than any needs, so only one that never ends meets it.
    const HANGS: Duration = Duration::from_secs(60);

    /// Run `case`; when it has not ended after [`HANGS`], say its name and end the process, so
    /// that a loop no limit stops fails the run instead of holding it.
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

    /// A server's sandbox and a game's.
    fn both() -> [(&'static str, Sandbox); 2] {
        let budget = || Arc::new(AtomicUsize::new(INSTRUCTIONS));
        [
            ("server", Sandbox::with_budget(budget()).unwrap()),
            ("game", Sandbox::for_game(budget()).unwrap()),
        ]
    }

    #[test]
    fn a_run_the_limit_stops_does_not_run_its_message_handler() {
        for (side, sandbox) in both() {
            let code = b"local function f() while true do end end xpcall(f, f)";
            let stopped = bounded(side, || sandbox.exec(code, "=main.lua")).unwrap_err();
            assert!(stopped.to_string().contains(LIMIT), "{side}: {stopped}");
            // Every other error reaches the handler as before, with arguments and results.
            sandbox
                .exec(
                    br#"
                    local ok, why = xpcall(function(a) error('x' .. a, 0) end,
                        function(why) return why .. '!' end, 1)
                    assert(not ok and why == 'x1!')
                    local same = function(...) return ... end
                    assert(select('#', xpcall(same, same, 1, nil)) == 3)
                    assert(not pcall(xpcall, same))
                    "#,
                    "=main.lua",
                )
                .unwrap();
        }
    }

    #[test]
    fn a_metatable_works_as_before_but_its_gc_is_never_called() {
        for (side, sandbox) in both() {
            let code = br#"
                local meta = { __index = { a = 1 }, __gc = function() while true do end end }
                local t = setmetatable({}, meta)
                assert(t.a == 1 and getmetatable(t) == meta and meta.__gc)
                for i = 1, 100 do setmetatable({}, meta) end
                assert(getmetatable(setmetatable(t, nil)) == nil)
                kept = setmetatable({}, meta)
                local shut = setmetatable({}, { __metatable = 'no' })
                local ok, why = pcall(setmetatable, shut, meta)
                assert(not ok and why:find('protected metatable') and meta.__gc)
                for _, call in ipairs({
                    function() setmetatable(1, meta) end,
                    function() setmetatable({}) end,
                    function() setmetatable({}, 1) end,
                }) do
                    local ok, why = pcall(call)
                    assert(not ok and why:find('^main.lua:%d+: bad argument'), why)
                end
            "#;
            bounded(side, || {
                sandbox.exec(code, "=main.lua").unwrap();
                sandbox.lua.gc_collect().unwrap();
                sandbox.lua.gc_collect().unwrap();
                // A state that closes calls what finalizers are left.
                drop(sandbox);
            });
        }
    }

    #[test]
    fn the_api_s_own_setmetatable_leaves_a_gc_out() {
        for (side, sandbox) in both() {
            let lua = &sandbox.lua;
            let primitives = lua.create_table().unwrap();
            give_api_functions(lua, &primitives).unwrap();
            lua.globals().set("P", primitives).unwrap();
            let code = br#"
                called = false
                local meta = { __index = { a = 1 } }
                assert(P.setmetatable({}, meta).a == 1)
                meta.__gc = function() called = true end
                assert(P.setmetatable({}, meta).a == 1 and meta.__gc == nil)
            "#;
            sandbox.exec(code, "=main.lua").unwrap();
            lua.gc_collect().unwrap();
            lua.gc_collect().unwrap();
            assert!(!lua.globals().get::<bool>("called").unwrap(), "{side}");
        }
    }

    #[test]
    fn a_game_has_no_os_nor_ways_to_load_code_and_running_out_of_memory_stops_the_thread() {
        let sandbox = Sandbox::for_game(Arc::new(AtomicUsize::new(INSTRUCTIONS))).unwrap();
        sandbox
            .exec(
                br#"
                assert(os == nil and io == nil and debug == nil and package == nil)
                assert(require == nil and load == nil and loadfile == nil and dofile == nil)
                assert(string.dump == nil and collectgarbage == nil)
                assert(("key=value"):match("(%w+)=(%w+)") == "key")
                assert(pcall(error, "x") == false and select(2, pcall(error, "x", 0)) == "x")
                local co = coroutine.create(function() error("inside", 0) end)
                assert(select(2, coroutine.resume(co)) == "inside")
                "#,
                "=test",
            )
            .unwrap();
        // The script catches the memory error and goes on: the thread is stopped all the same.
        let error = sandbox
            .exec(
                br#"
                local ok = pcall(function()
                    local t = {}
                    while true do t[#t + 1] = ("x"):rep(4096) .. #t end
                end)
                assert(not ok)
                local t = {}
                for i = 1, 10 do t[i] = i end
                "#,
                "=test",
            )
            .unwrap_err();
        assert!(matches!(error, mlua::Error::MemoryError(_)), "{error}");
        // And the state is usable again for its other threads.
        sandbox.exec(b"local t = { 1, 2, 3 }", "=test").unwrap();
        // The server's own scripts keep their clock.
        let server = Sandbox::new().unwrap();
        server
            .exec(
                b"assert(type(os.time()) == 'number' and os.execute == nil and string.dump == nil)",
                "=test",
            )
            .unwrap();
    }

    #[test]
    fn exec_runs_text_to_its_end_and_refuses_a_yield_or_bytecode() {
        let sandbox = Sandbox::new().unwrap();
        let yielded = sandbox
            .exec(b"coroutine.yield(1)", "=main.lua")
            .unwrap_err();
        assert!(
            yielded.to_string().contains("top-level code cannot yield"),
            "{yielded}"
        );
        // A precompiled chunk (it starts with the escape byte) does not load.
        assert!(sandbox.exec(b"\x1bLua\x54\x00", "=main.lua").is_err());
        // Errors come back as they are, under the chunk's name.
        let failed = sandbox.exec(b"error('no')", "=main.lua").unwrap_err();
        assert!(failed.to_string().contains("main.lua:1: no"), "{failed}");
        sandbox.exec(b"local done = true", "=main.lua").unwrap();
    }
}
