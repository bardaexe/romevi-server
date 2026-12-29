// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The state every resource runs in: Pluto with its safe libraries only (each an allowlist,
//! `allowed.rs`), a memory limit, and an instruction budget no script can get around.
use super::{allowed, warnings::Warnings};
use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Thread, VmState};
use romevi_pluto::record::Recorder;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// The memory one resource's state may use.
pub const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
/// The instructions one run of a thread (one resume) may execute.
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

/// Where the API's own code finds an `xpcall` for its own handlers (`P.xpcall`), without the check a
/// script's needs, so that a promise costs a script what it always did. Scripts cannot reach the
/// registry.
const API_XPCALL: &str = "romevi.api.xpcall";

/// Once a run is out of instructions, a script must not catch that and go on. The hook raises
/// an error wherever the script is (a forced yield is lost where Lua cannot yield, inside a
/// callback of a C function such as `table.sort`'s comparator, and the loop would go on), and
/// these wrappers take over from anything that catches errors: while the budget is spent they
/// yield the coroutine where it can yield, else raise the error again, so the run unwinds to
/// the host whatever the script wrapped around it.
const GUARDS: &str = r#"
local spent, error, isyieldable, yield, pcall, xpcall, resume, close, wrap = ...
local type = type
local function guard(...)
    if spent() then
        if isyieldable() then yield() end
        error('resource instruction limit', 0)
    end
    return ...
end
_G.pcall = function(...) return guard(pcall(...)) end
-- A message handler runs where the error was raised, before anything unwinds. For the limit that is
-- inside the hook, where hooks are off: a handler that loops would never meet a limit again, so none
-- is called for it.
_G.xpcall = function(f, handler, ...)
    if type(handler) ~= 'function' then return guard(xpcall(f, handler, ...)) end
    local function handle(...)
        if spent() then return (...) end
        return handler(...)
    end
    return guard(xpcall(f, handle, ...))
end
coroutine.resume = function(...) return guard(resume(...)) end
coroutine.close = function(...) return guard(close(...)) end
coroutine.wrap = function(...)
    local wrapped = wrap(...)
    return function(...) return guard(wrapped(...)) end
end
return function(...) return guard(xpcall(...)) end
"#;

/// How a state is made: its language mode, which side it is for, and whether its instructions
/// are counted.
#[derive(Clone, Copy)]
struct Kind {
    /// Pluto's compatible mode (the resource's `compatible_mode = true`).
    compatible: bool,
    /// For a player's game: no `os`, and every string pattern metered.
    game: bool,
    /// The instruction hook; a scratch state has none.
    metered: bool,
}

#[derive(Clone)]
pub struct Sandbox {
    pub lua: Lua,
    /// What is left of the current run's instructions; shared by every resource of a runtime.
    budget: Arc<AtomicUsize>,
    /// Set in a player's game only ([`Sandbox::for_game`]): the state ran out of memory.
    exhausted: Option<Arc<AtomicBool>>,
    /// How long its threads have run in all.
    busy: Arc<super::busy::Busy>,
    /// What it costs besides (`crate::figures`).
    counters: Arc<crate::figures::Counters>,
    /// The recording of its functions, on or off.
    recorder: Arc<Recorder>,
    /// Where its warnings go.
    warnings: Arc<Warnings>,
    /// Whether it is in Pluto's compatible mode.
    compatible: bool,
}

impl Sandbox {
    /// A sandbox on an instruction budget of its own, in Pluto's default mode.
    pub fn new() -> mlua::Result<Self> {
        Self::with_budget(Arc::new(AtomicUsize::new(INSTRUCTIONS)), false)
    }

    /// The sandbox of a server resource, charging `budget`; `compatible` is the manifest's
    /// `compatible_mode`.
    pub fn with_budget(budget: Arc<AtomicUsize>, compatible: bool) -> mlua::Result<Self> {
        let kind = Kind {
            compatible,
            game: false,
            metered: true,
        };
        Self::build(budget, kind)
    }

    /// A state with a resource's libraries and no instruction budget, to compile or inspect
    /// code outside a running resource (the reference's checks, an in-game function's text).
    pub fn scratch(compatible: bool) -> mlua::Result<Self> {
        let kind = Kind {
            compatible,
            game: false,
            metered: false,
        };
        Self::build(Arc::new(AtomicUsize::new(usize::MAX)), kind)
    }

    /// The state as Pluto opens it, its libraries kept to the allowlists, the guards and the
    /// hook in place.
    fn build(budget: Arc<AtomicUsize>, kind: Kind) -> mlua::Result<Self> {
        let libs = StdLib::TABLE
            | StdLib::STRING
            | StdLib::MATH
            | StdLib::UTF8
            | StdLib::COROUTINE
            | StdLib::OS;
        romevi_pluto::search_in_linear_time();
        let lua = Lua::new_with(libs, LuaOptions::new())?;
        if kind.compatible {
            romevi_pluto::set_compatible(&lua, true)?;
        }
        let warnings = Arc::new(Warnings::new(kind.compatible));
        lua.set_app_data(Arc::clone(&warnings));
        let counters = Arc::new(crate::figures::Counters::default());
        // Found again by what the server does for its scripts (`figures::database_call`).
        lua.set_app_data(Arc::clone(&counters));
        let sink = Arc::clone(&warnings);
        lua.set_warning_function(move |_, text, more| {
            sink.piece(text, more);
            Ok(())
        });
        lua.set_memory_limit(MEMORY_LIMIT)?;
        keep_allowed(&lua, kind.game)?;
        super::strings::install(&lua, &budget)?;
        if kind.game {
            crate::pattern::install(&lua, &budget)?;
        }
        crate::pattern::install_rfind(&lua, &budget)?;
        super::library::install(&lua, &budget)?;
        install_guards(&lua, &budget)?;
        if kind.metered {
            install_hook(&lua, &budget)?;
        }
        Ok(Self {
            lua,
            budget,
            exhausted: None,
            busy: Arc::default(),
            counters,
            recorder: Arc::default(),
            warnings,
            compatible: kind.compatible,
        })
    }

    /// The sandbox for a server's code in a player's game. Servers are not trusted there:
    /// on top of [`Sandbox::with_budget`] it has no `os` at all; string patterns are matched by
    /// a matcher whose every step counts against the instruction budget (`crate::pattern`),
    /// so no pattern can hold the game inside one call; and running out of memory stops the
    /// thread even when the script catches the error. Its warnings go nowhere.
    pub fn for_game(budget: Arc<AtomicUsize>, compatible: bool) -> mlua::Result<Self> {
        let kind = Kind {
            compatible,
            game: true,
            metered: true,
        };
        let mut sandbox = Self::build(budget, kind)?;
        let lua = &sandbox.lua;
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

    /// Whether this state is in Pluto's compatible mode.
    pub fn compatible(&self) -> bool {
        self.compatible
    }

    /// The warnings of this state: Pluto's, the scripts' own, and those of its in-game functions.
    pub(crate) fn warnings(&self) -> &Warnings {
        &self.warnings
    }

    /// Hand every warning of this state to `sink` from now on.
    pub fn on_warning(&self, sink: super::warnings::Sink) {
        self.warnings.set_sink(sink);
    }

    /// One run of `thread`, on a full instruction budget.
    pub fn resume(
        &self,
        thread: &Thread,
        args: mlua::MultiValue,
    ) -> mlua::Result<mlua::MultiValue> {
        self.budget.store(INSTRUCTIONS, Ordering::Relaxed);
        let result = self.recorder.run(&self.lua, thread, || {
            self.busy.time(|| thread.resume::<mlua::MultiValue>(args))
        });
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

    /// What this sandbox costs besides its time.
    pub(crate) fn counters(&self) -> &crate::figures::Counters {
        &self.counters
    }

    /// The recording of this sandbox's functions.
    pub(crate) fn recorder(&self) -> &Arc<Recorder> {
        &self.recorder
    }

    /// Run `bytes` (Pluto source; bytecode is refused) to the end as a new thread.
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

    /// `source` compiled as text under the chunk name `chunk`; precompiled chunks fail.
    fn text_chunk(&self, source: &[u8], chunk: &str) -> mlua::Result<mlua::Function> {
        let named = self.lua.load(script_text(source)).set_name(chunk);
        named.set_mode(mlua::ChunkMode::Text).into_function()
    }
}

/// Keep of every library what its allowlist names, and of the globals what [`allowed::BASE`]
/// names; a player's `game` has no `os`.
fn keep_allowed(lua: &Lua, game: bool) -> mlua::Result<()> {
    let globals = lua.globals();
    for (name, kept) in allowed::LIBRARIES {
        if let mlua::Value::Table(library) = globals.get::<mlua::Value>(*name)? {
            allowed::keep_only(&library, kept)?;
        }
    }
    allowed::keep_only(&globals, allowed::BASE)?;
    if game {
        globals.set("os", mlua::Nil)?;
    }
    Ok(())
}

/// The wrappers of [`GUARDS`] around everything that catches errors.
fn install_guards(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let globals = lua.globals();
    let counter = Arc::clone(budget);
    let spent = lua.create_function(move |_, ()| Ok(counter.load(Ordering::Relaxed) < STEP))?;
    let coroutine: mlua::Table = globals.get("coroutine")?;
    let guards = lua.load(GUARDS).set_name("=api/sandbox");
    let api_xpcall = guards.call::<mlua::Function>((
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
    lua.set_named_registry_value(API_XPCALL, api_xpcall)
}

/// The instruction hook: every thread made afterwards, and every coroutine those make,
/// inherits it.
fn install_hook(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let counter = Arc::clone(budget);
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
    )
}

/// Give the API's code its own `xpcall` ([`API_XPCALL`]), and the `setmetatable` every script has
/// (it leaves a `__gc` out: `romevi_pluto::count_loops`), and the search for the name a script
/// meant ([`super::closest`]).
pub(crate) fn give_api_functions(lua: &Lua, primitives: &mlua::Table) -> mlua::Result<()> {
    let xpcall: mlua::Function = lua.named_registry_value(API_XPCALL)?;
    let setmetatable: mlua::Function = lua.globals().get("setmetatable")?;
    primitives.set("xpcall", xpcall)?;
    primitives.set("setmetatable", setmetatable)?;
    primitives.set(
        "closest",
        lua.create_function(|_, (name, names): (mlua::String, Vec<String>)| {
            // A name that is no text (any bytes make a key) was never one of them.
            let name = name.to_string_lossy();
            Ok(super::closest::closest(&name, &names).map(str::to_owned))
        })?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_has_no_os_nor_ways_to_load_code_and_running_out_of_memory_stops_the_thread() {
        let sandbox = Sandbox::for_game(Arc::new(AtomicUsize::new(INSTRUCTIONS)), false).unwrap();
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
        for header in [&b"\x1bLua\x54\x00"[..], b"\x1bLua\x55\x00", b"\x1bLuaUP"] {
            assert!(sandbox.exec(header, "=main.lua").is_err());
        }
        // Errors come back as they are, under the chunk's name.
        let failed = sandbox.exec(b"error('no')", "=main.lua").unwrap_err();
        assert!(failed.to_string().contains("main.lua:1: no"), "{failed}");
        sandbox.exec(b"local done = true", "=main.lua").unwrap();
    }

    #[test]
    fn the_api_s_own_setmetatable_leaves_a_gc_out() {
        for game in [false, true] {
            let budget = Arc::new(AtomicUsize::new(INSTRUCTIONS));
            let sandbox = if game {
                Sandbox::for_game(budget, false).unwrap()
            } else {
                Sandbox::with_budget(budget, false).unwrap()
            };
            let lua = &sandbox.lua;
            let primitives = lua.create_table().unwrap();
            give_api_functions(lua, &primitives).unwrap();
            lua.globals().set("P", primitives).unwrap();
            let code = br#"
                called = false
                local meta = { __index = { a = 1 } }
                assert(P.setmetatable({}, meta).a == 1)
                meta.__gc = function() called = true end
                assert(P.setmetatable({}, meta).a == 1)
            "#;
            sandbox.exec(code, "=main.lua").unwrap();
            lua.gc_collect().unwrap();
            lua.gc_collect().unwrap();
            assert!(
                !lua.globals().get::<bool>("called").unwrap(),
                "game: {game}"
            );
        }
    }
}
