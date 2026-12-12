use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Thread, VmState};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
pub const INSTRUCTIONS: usize = 100_000;

#[derive(Clone)]
pub struct Sandbox {
    pub lua: Lua,
    budget: Arc<AtomicUsize>,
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
        Ok(Self { lua, budget })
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
            return Err(mlua::Error::runtime("top-level scripts cannot Wait"));
        }
        Ok(())
    }
}
