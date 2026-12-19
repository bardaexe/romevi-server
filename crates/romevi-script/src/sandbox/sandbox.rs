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

/// Once a run is out of instructions, a script must not catch that and go on. The hook raises
/// an error wherever the script is (a forced yield is lost where Lua cannot yield, inside a
/// callback of a C function such as `table.sort`'s comparator, and the loop would go on), and
/// these wrappers take over from anything that catches errors: while the budget is spent they
/// yield the coroutine where it can yield, else raise the error again, so the run unwinds to
/// the host whatever the script wrapped around it.
const GUARDS: &str = r#"
local spent, error, isyieldable, yield, pcall, xpcall, resume, close, wrap = ...
local function guard(...)
    if spent() then
        if isyieldable() then yield() end
        error('resource instruction limit', 0)
    end
    return ...
end
_G.pcall = function(...) return guard(pcall(...)) end
_G.xpcall = function(...) return guard(xpcall(...)) end
coroutine.resume = function(...) return guard(resume(...)) end
coroutine.close = function(...) return guard(close(...)) end
coroutine.wrap = function(...)
    local wrapped = wrap(...)
    return function(...) return guard(wrapped(...)) end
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
        globals
            .get::<mlua::Table>("string")?
            .set("dump", mlua::Nil)?;

        let counter = Arc::clone(&budget);
        let spent = lua.create_function(move |_, ()| Ok(counter.load(Ordering::Relaxed) < STEP))?;
        let coroutine: mlua::Table = globals.get("coroutine")?;
        lua.load(GUARDS).set_name("=api/sandbox").call::<()>((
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
        lua.load(
            r#"
            local out_of_memory, pcall, xpcall, resume, close, error = ...
            local function check(ok, ...)
                if not ok and out_of_memory((...)) then error((...), 0) end
                return ok, ...
            end
            _G.pcall = function(...) return check(pcall(...)) end
            _G.xpcall = function(...) return check(xpcall(...)) end
            coroutine.resume = function(...) return check(resume(...)) end
            coroutine.close = function(...) return check(close(...)) end
            "#,
        )
        .set_name("=sandbox")
        .call::<()>((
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
        ))?;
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
        let named = self.lua.load(source).set_name(chunk);
        named.set_mode(mlua::ChunkMode::Text).into_function()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
