use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Thread, VmState};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

pub const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
pub const INSTRUCTIONS: usize = 100_000;

/// Steps one pattern call may cost in a game, at worst.
const PATTERN_STEPS: f64 = 1.0e9;

/// Whether matching `pattern` against `length` bytes stays within [`PATTERN_STEPS`] at
/// worst: each repetition (`*`, `+`, `-`, `?`) can multiply the work by the text's length.
/// An estimate from above, not a measurement: it refuses some patterns that would have
/// been quick (three repetitions over more than 1,000 bytes), and none that stall.
fn affordable(length: usize, pattern: &[u8]) -> bool {
    if pattern.len() > 512 || length > 1024 * 1024 {
        return false;
    }
    let mut repetitions = 0i32;
    let mut escaped = false;
    for byte in pattern {
        if escaped {
            escaped = false;
        } else if *byte == b'%' {
            escaped = true;
        } else if matches!(byte, b'*' | b'+' | b'-' | b'?') {
            repetitions += 1;
        }
    }
    // One pass over the text for the anchor's position, one factor a repetition.
    (length.max(1) as f64).powi(repetitions.max(1)) <= PATTERN_STEPS
}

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
        Ok(Self { lua, budget })
    }

    /// The sandbox for a server's code in a player's game. Servers are not trusted there:
    /// on top of [`Sandbox::with_budget`] it has no `os` at all, and string patterns that
    /// could run for minutes inside one call (which the instruction limit cannot see) are
    /// refused.
    pub fn for_game(budget: Arc<AtomicUsize>) -> mlua::Result<Self> {
        let sandbox = Self::with_budget(budget)?;
        let lua = &sandbox.lua;
        lua.globals().set("os", mlua::Nil)?;
        let string: mlua::Table = lua.globals().get("string")?;
        for name in ["find", "match", "gmatch", "gsub"] {
            let original: mlua::Function = string.get(name)?;
            string.set(
                name,
                lua.create_function(move |_, args: mlua::MultiValue| {
                    let mut values = args.iter();
                    if let (Some(mlua::Value::String(subject)), Some(mlua::Value::String(pattern))) =
                        (values.next(), values.next())
                        && !affordable(subject.as_bytes().len(), &pattern.as_bytes())
                    {
                        return Err(mlua::Error::runtime(format!(
                            "string.{name}: this pattern could take too long on a text this long"
                        )));
                    }
                    original.call::<mlua::MultiValue>(args)
                })?,
            )?;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_that_could_stall_a_game_are_refused_and_ordinary_ones_run() {
        // What scripts write every day.
        assert!(affordable(100_000, b"hello"));
        assert!(affordable(1_000, b"^%s*(.-)%s*$"));
        assert!(affordable(4_096, b"(%w+)=(%w+)"));
        assert!(affordable(200, b"^(%d+)%.(%d+)%.(%d+)$"));
        // A `-` inside a set or after `%` is no repetition.
        assert!(affordable(1_000_000, b"%-%-") && !affordable(2_000_000, b"x"));
        // Many open-ended repetitions over a long text: minutes inside one call.
        assert!(!affordable(100_000, b".-.-.-.-x"));
        assert!(!affordable(10_000, b"a*a*a*b") && !affordable(100_000, b"^%s*(.-)%s*$"));
        assert!(!affordable(10, &[b'a'; 600]));

        let sandbox = Sandbox::for_game(Arc::new(AtomicUsize::new(INSTRUCTIONS))).unwrap();
        sandbox
            .exec(
                br#"
                assert(os == nil and io == nil and debug == nil and package == nil)
                assert(require == nil and load == nil and loadfile == nil and dofile == nil)
                assert(string.dump == nil and collectgarbage == nil)
                assert(("key=value"):match("(%w+)=(%w+)") == "key")
                assert(("a,b"):gsub(",", ";") == "a;b")
                for word in ("one two"):gmatch("%a+") do assert(#word == 3) end
                local ok, why = pcall(string.find, ("a"):rep(20000), "a*a*a*b")
                assert(not ok and tostring(why):find("too long", 1, true))
                "#,
                "=test",
            )
            .unwrap();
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
