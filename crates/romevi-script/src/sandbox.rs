// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Thread, VmState};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

pub const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
pub const INSTRUCTIONS: usize = 100_000;

#[derive(Clone)]
pub struct Sandbox {
    pub lua: Lua,
    budget: Arc<AtomicUsize>,
    /// In a game: the script ran out of memory, whether or not it caught the error.
    exhausted: Option<Arc<AtomicBool>>,
}

impl Sandbox {
    pub fn new() -> mlua::Result<Self> {
        Self::with_budget(Arc::new(AtomicUsize::new(INSTRUCTIONS)))
    }

    pub fn with_budget(budget: Arc<AtomicUsize>) -> mlua::Result<Self> {
        let lua = Lua::new_with(
            StdLib::TABLE
                | StdLib::STRING
                | StdLib::MATH
                | StdLib::UTF8
                | StdLib::COROUTINE
                | StdLib::OS,
            LuaOptions::default(),
        )?;
        lua.set_memory_limit(MEMORY_LIMIT)?;
        let globals = lua.globals();
        let os: mlua::Table = globals.get("os")?;
        let safe_os = lua.create_table()?;
        for name in ["time", "clock", "date", "difftime"] {
            safe_os.set(name, os.get::<mlua::Value>(name)?)?;
        }
        globals.set("os", safe_os)?;
        for name in [
            "io",
            "debug",
            "package",
            "require",
            "dofile",
            "loadfile",
            "load",
            "collectgarbage",
        ] {
            globals.set(name, mlua::Nil)?;
        }
        // Bytecode can break out of any sandbox: none is loaded, and none is made.
        globals
            .get::<mlua::Table>("string")?
            .set("dump", mlua::Nil)?;
        let remaining = Arc::clone(&budget);
        lua.set_global_hook(
            HookTriggers::new().every_nth_instruction(1000),
            move |_, _| {
                // Yield cannot be swallowed by pcall. The host discards this coroutine.
                if remaining
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                        n.checked_sub(1000)
                    })
                    .is_err()
                {
                    Ok(VmState::Yield)
                } else {
                    Ok(VmState::Continue)
                }
            },
        )?;
        Ok(Self {
            lua,
            budget,
            exhausted: None,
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

    pub fn resume(
        &self,
        thread: &Thread,
        args: mlua::MultiValue,
    ) -> mlua::Result<mlua::MultiValue> {
        self.budget.store(INSTRUCTIONS, Ordering::Relaxed);
        let result = thread.resume(args);
        if self.budget.load(Ordering::Relaxed) < 1000 {
            return Err(mlua::Error::runtime("resource instruction limit"));
        }
        if let Some(exhausted) = &self.exhausted
            && exhausted.swap(false, Ordering::Relaxed)
        {
            // What it held is not needed any more: its thread is not resumed again.
            let _ = self.lua.gc_collect();
            return Err(mlua::Error::MemoryError(
                "the resource used all of its memory".into(),
            ));
        }
        result
    }

    pub fn exec(&self, bytes: &[u8], name: &str) -> mlua::Result<()> {
        let function = self
            .lua
            .load(bytes)
            .set_mode(mlua::ChunkMode::Text)
            .set_name(name)
            .into_function()?;
        let thread = self.lua.create_thread(function)?;
        self.resume(&thread, mlua::MultiValue::new())?;
        if thread.status() == mlua::ThreadStatus::Resumable {
            return Err(mlua::Error::runtime("top-level code cannot yield"));
        }
        Ok(())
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
}
