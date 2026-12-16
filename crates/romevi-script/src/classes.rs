// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The API's classes in the runtime (docs/design/SCRIPT-API.md, 8.3). The classes are Lua files
//! that ship inside the runtime (`src/api/*.lua`, listed by `build.rs`); they are built over
//! primitives this file registers in a table only they can reach (`P`), and declared through one
//! helper (`api/class.lua`) that records them. That record is what the reference is checked
//! against (`Runtime::records`).
//!
//! A server resource starts in this order: `print`; the core primitives below
//! ([`install`]); the server's initializer, which may add primitives of its own through
//! [`primitives`]; the class files and the helper's `finish` ([`load`]); then the resource's
//! scripts, each top level as a thread that may wait ([`exec`]).
//!
//! Hooks are fired from Rust by their id (`'Server.OnTick'`, `'Player.OnDied'`) with
//! [`Runtime::fire`]: each resource's handlers run in the order they were registered, the
//! resources in the order they started, each handler as its own thread.
use crate::{
    exports::Transfer,
    runtime::{Outbound, Resource, Runtime, State},
    scheduler::Task,
    surface::ClassRecord,
};
use mlua::{Function, Lua, LuaSerdeExt, MultiValue, Table, Thread, ThreadStatus, Value};
use romevi_session::resource::cache::CachedResource;
use std::{
    sync::{Arc, Mutex, MutexGuard, atomic::AtomicUsize},
    time::Duration,
};

include!(concat!(env!("OUT_DIR"), "/api_files.rs"));

/// The primitives table `P` of a resource.
const PRIMITIVES: &str = "romevi.primitives";
/// The helper `api` of a resource, for the runtime's own tests.
const API: &str = "romevi.api";
/// Threads that may wait: keys of a table with weak keys.
const WAITING: &str = "romevi.waiting";
/// What `Thread.Wait` yields after the milliseconds, so the top level of a script can tell it
/// from a bare `coroutine.yield`.
const MARK: &str = "romevi.mark";
/// Hooks by id: `{ asks, from, single, nowait, entries = { { fn = handler }... } }`.
const HOOKS: &str = "romevi.hooks";
/// What `api.finish` returned.
const RECORD: &str = "romevi.record";
/// The helper's functions that take an object across to another resource (exports.rs).
pub(crate) const OUTWARD: &str = "romevi.outward";
pub(crate) const INWARD: &str = "romevi.inward";
/// The most threads (waiting handlers included) and timers a resource has.
pub(crate) const THREADS: usize = 128;
/// The most events waiting for the next tick.
const EMITTED: usize = 256;
/// The most bytes of a command's answer (what its handler returned); the rest is cut.
const REPLY: usize = 2048;
/// `Server.OnTick` fires at most 100 times a second.
const TICK: Duration = Duration::from_millis(10);

/// A resource's primitives table: the server's initializer (`Runtime::configure`) adds its own
/// to it, for the class files to build on. Only server resources have one.
pub fn primitives(lua: &Lua) -> mlua::Result<Table> {
    lua.named_registry_value(PRIMITIVES)
}

/// Who set each name of `P` (debug builds only): [`part`]'s record.
const OWNERS: &str = "romevi.primitives.owners";

/// Run one part of a resource's primitives (`owner`: the core, a stream's file, a server
/// initializer). In debug builds, and so in every test, a part that replaces a name of `P` that
/// another part set fails the resource's start, naming the name and both parts: each stream puts
/// its own names on `P`, and none may take another's (SCRIPT-API.md 8.3.2).
pub(crate) fn part(
    lua: &Lua,
    owner: &str,
    install: impl FnOnce() -> mlua::Result<()>,
) -> mlua::Result<()> {
    if !cfg!(debug_assertions) {
        return install();
    }
    let Ok(p) = primitives(lua) else {
        return install();
    };
    let owners = match lua.named_registry_value::<Option<Table>>(OWNERS)? {
        Some(owners) => owners,
        None => {
            let owners = lua.create_table()?;
            lua.set_named_registry_value(OWNERS, &owners)?;
            owners
        }
    };
    // What was set before the first part (the table's own names) is the core's.
    let before: Vec<(Value, Value)> = p.pairs().collect::<mlua::Result<_>>()?;
    for (key, _) in &before {
        if owners.raw_get::<Value>(key.clone())?.is_nil() {
            owners.raw_set(key.clone(), "the core")?;
        }
    }
    install()?;
    for (key, value) in &before {
        if p.raw_get::<Value>(key.clone())? != *value {
            let first: String = owners.raw_get(key.clone())?;
            return Err(mlua::Error::runtime(format!(
                "P.{}: {owner} replaced what {first} set; a part of the API must not take another's name",
                key.to_string()?
            )));
        }
    }
    for pair in p.pairs::<Value, Value>() {
        let (key, _) = pair?;
        if owners.raw_get::<Value>(key.clone())?.is_nil() {
            owners.raw_set(key, owner)?;
        }
    }
    Ok(())
}

/// A timer of `Timer.After` or `Timer.Every`.
pub(crate) struct TimerEntry {
    id: u64,
    due: Duration,
    every: Option<Duration>,
    function: Function,
    /// Its last call, while that may still be waiting (Every).
    thread: Option<Thread>,
}

pub(crate) struct Context<'a> {
    pub name: &'a str,
    pub bundle: &'a CachedResource,
    pub convars: crate::Convars,
    pub aces: crate::ace::Aces,
    pub exports: crate::exports::ExportRegistry,
    pub budget: Arc<AtomicUsize>,
}

fn lock(state: &Arc<Mutex<State>>) -> mlua::Result<MutexGuard<'_, State>> {
    state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// Let `thread` wait (`Thread.Wait`, `promise:Await`).
pub(crate) fn waitable(lua: &Lua, thread: &Thread) -> mlua::Result<()> {
    lua.named_registry_value::<Table>(WAITING)?
        .raw_set(thread, true)
}

/// The milliseconds a thread asked to wait, from the first value it yielded: none or nil is no
/// wait; anything but a whole number from 0 up is no valid wait.
pub(crate) fn delay(values: &MultiValue) -> Option<u64> {
    match values.front() {
        None | Some(Value::Nil) => Some(0),
        Some(Value::Integer(ms)) => u64::try_from(*ms).ok(),
        Some(Value::Number(ms)) if *ms >= 0.0 && ms.fract() == 0.0 && *ms < u64::MAX as f64 => {
            Some(*ms as u64)
        }
        _ => None,
    }
}

/// A thread that yielded `values` waits as a task of the resource.
pub(crate) fn keep_waiting(
    state: &Arc<Mutex<State>>,
    thread: Thread,
    values: &MultiValue,
) -> mlua::Result<()> {
    let ms = delay(values)
        .ok_or_else(|| mlua::Error::runtime("Wait requires nonnegative integer milliseconds"))?;
    let mut state = lock(state)?;
    if state.tasks.len() >= THREADS {
        return Err(mlua::Error::runtime(
            "thread limit: a resource has at most 128 threads, waiting handlers and timers included",
        ));
    }
    let due = state.now.saturating_add(Duration::from_millis(ms));
    state.tasks.push(Task { thread, due });
    Ok(())
}

/// Where a script called an API function from: the first frame that is not one of the API's own
/// files, as `resource/file.lua:3: `; empty when there is none.
pub(crate) fn caller(lua: &Lua, (): ()) -> mlua::Result<String> {
    for level in 1..64 {
        let found = lua.inspect_stack(level, |debug| {
            let source = debug.source();
            let chunk = source.source.as_deref().unwrap_or_default();
            if source.what == "C" || chunk.starts_with("=api/") {
                None
            } else {
                Some(format!(
                    "{}:{}: ",
                    source.short_src.as_deref().unwrap_or("?"),
                    debug.current_line().map_or(-1, |line| line as i64)
                ))
            }
        });
        match found {
            None => break,
            Some(Some(text)) => return Ok(text),
            Some(None) => {}
        }
    }
    Ok(String::new())
}

/// The script's part of the stack, as Lua's own traceback writes it: `stack traceback:` and a
/// line for each frame of the resource's files (the API's own files and C are left out). Where a
/// promise was rejected, for a rejection nobody handles.
pub(crate) fn traceback(lua: &Lua, (): ()) -> mlua::Result<String> {
    let mut text = String::from("stack traceback:");
    for level in 1..64 {
        let line = lua.inspect_stack(level, |debug| {
            let source = debug.source();
            let chunk = source.source.as_deref().unwrap_or_default();
            if source.what == "C" || chunk.starts_with("=api/") || chunk.starts_with("=sandbox") {
                return None;
            }
            let at = source.short_src.as_deref().unwrap_or("?");
            let current = debug.current_line().map_or(-1, |line| line as i64);
            let names = debug.names();
            let what = match (source.what, names.name.as_deref()) {
                ("main", _) => "in main chunk".to_owned(),
                (_, Some(name)) => format!("in function '{name}'"),
                _ => format!("in function <{at}:{}>", source.line_defined.unwrap_or(0)),
            };
            Some(format!("\n\t{at}:{current}: {what}"))
        });
        match line {
            None => break,
            Some(Some(line)) => text.push_str(&line),
            Some(None) => {}
        }
    }
    Ok(text)
}

/// A resource's rejections nobody handled by the end of the tick (`api/promise.lua`), as
/// errors with the traceback of where each was rejected; at most eight a tick, then a count.
pub(crate) fn unhandled_rejections(resource: &Resource, owner: &str) -> Vec<String> {
    let lua = &resource.vm.lua;
    let result = (|| {
        let p: Table = lua.named_registry_value(PRIMITIVES)?;
        let Ok(check) = p.get::<Function>("unhandledRejections") else {
            return Ok(Vec::new());
        };
        let thread = lua.create_thread(check)?;
        let found = resource.vm.resume(&thread, MultiValue::new())?;
        let Some(Value::Table(list)) = found.into_iter().next() else {
            return Ok(Vec::new());
        };
        let mut errors = Vec::new();
        let total = list.raw_len();
        for item in list.sequence_values::<Table>().take(8) {
            let item = item?;
            let reason: String = item.get(1)?;
            let trace: Option<String> = item.get(2)?;
            let text = match trace {
                Some(trace) if trace.contains('\n') => format!("{reason}\n{trace}"),
                _ => reason,
            };
            errors.push(crate::failure::with_traceback(
                owner,
                "unhandled rejection",
                &mlua::Error::RuntimeError(text),
            ));
        }
        if total > 8 {
            errors.push(format!(
                "{owner}/unhandled rejection: {} more rejections nobody handled this tick",
                total - 8
            ));
        }
        Ok::<_, mlua::Error>(errors)
    })();
    result.unwrap_or_else(|error| {
        vec![crate::failure::in_handler(
            owner,
            "unhandled rejection",
            &error,
        )]
    })
}

/// The core primitives of a server resource.
pub(crate) fn install(resource: &Resource, context: Context) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let p = lua.create_table()?;
    lua.set_named_registry_value(PRIMITIVES, &p)?;
    let waiting = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.set("__mode", "k")?;
    waiting.set_metatable(Some(weak))?;
    lua.set_named_registry_value(WAITING, &waiting)?;
    p.set("waiting", waiting)?;
    let mark = lua.create_table()?;
    lua.set_named_registry_value(MARK, &mark)?;
    p.set("mark", mark)?;
    let hooks = lua.create_table()?;
    lua.set_named_registry_value(HOOKS, &hooks)?;
    p.set("hooks", hooks)?;
    p.set("name", context.name)?;
    p.set("stopping", false)?;
    p.set("where", lua.create_function(caller)?)?;
    p.set("traceback", lua.create_function(traceback)?)?;
    p.set(
        "transfer",
        lua.create_function(|lua, (outward, inward): (Function, Function)| {
            lua.set_named_registry_value(OUTWARD, outward)?;
            lua.set_named_registry_value(INWARD, inward)
        })?,
    )?;
    p.set("quiet", crate::failure::QUIET)?;
    part(lua, "the core's threads", || threads(resource, &p))?;
    part(lua, "the core's server", || server(resource, &p, &context))?;
    // Natives and in-game functions (streams 3e and 3f).
    part(lua, "natives.rs", || {
        crate::natives::primitives(resource, &p, context.name)
    })?;
    part(lua, "ingame/server.rs", || {
        crate::ingame::server::primitives(resource, &p, context.name)
    })?;
    // Web, pages, presence and profiles (stream 3d).
    part(lua, "http.rs", || crate::http::primitives(resource, &p))?;
    part(lua, "nui.rs", || crate::nui::primitives(resource, &p))?;
    part(lua, "presence.rs", || {
        crate::presence::primitives(resource, &p)
    })?;
    part(lua, "profiles.rs", || {
        crate::profiles::primitives(resource, &p)
    })?;
    // Players, fights, the world and streets (stream 3a).
    part(lua, "players.rs", || {
        crate::players::primitives(resource, &p, context.name, Arc::clone(&context.aces))
    })?;
    part(lua, "exports.rs", || {
        crate::exports::primitives(
            &p,
            lua,
            context.name,
            context.exports.clone(),
            Arc::clone(&context.budget),
        )
    })
}

/// Hooks, threads, timers and events.
fn threads(resource: &Resource, p: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "listen",
        lua.create_function(move |_, (id, delta): (String, i64)| {
            let mut state = lock(&state)?;
            let count = state.listening.entry(id.clone()).or_default();
            *count += delta;
            if *count <= 0 {
                state.listening.remove(&id);
            }
            Ok(())
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "spawn",
        lua.create_function(move |lua, function: Function| {
            let mut state = lock(&state)?;
            if state.tasks.len() + state.timers.len() >= THREADS {
                return Ok(false);
            }
            let thread = lua.create_thread(function)?;
            waitable(lua, &thread)?;
            let due = state.now;
            state.tasks.push(Task { thread, due });
            Ok(true)
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "timer",
        lua.create_function(move |_, (ms, every, function): (u64, bool, Function)| {
            let mut state = lock(&state)?;
            if state.tasks.len() + state.timers.len() >= THREADS {
                return Ok(None);
            }
            state.next_timer += 1;
            let id = state.next_timer;
            let period = Duration::from_millis(ms);
            let due = state.now.saturating_add(period);
            state.timers.push(TimerEntry {
                id,
                due,
                every: every.then_some(period),
                function,
                thread: None,
            });
            Ok(Some(id))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "cancelTimer",
        lua.create_function(move |_, id: u64| {
            let mut state = lock(&state)?;
            let before = state.timers.len();
            state.timers.retain(|timer| timer.id != id);
            Ok(state.timers.len() != before)
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "timerActive",
        lua.create_function(move |_, id: u64| {
            Ok(lock(&state)?.timers.iter().any(|timer| timer.id == id))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "now",
        lua.create_function(move |_, ()| {
            i64::try_from(lock(&state)?.now.as_millis()).map_err(mlua::Error::external)
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "emit",
        lua.create_function(move |lua, (name, values): (String, MultiValue)| {
            let mut state = lock(&state)?;
            if state.emitted.len() >= EMITTED {
                return Ok(false);
            }
            let args = lua.create_table()?;
            args.set("n", values.len())?;
            for (index, value) in values.into_iter().enumerate() {
                args.raw_set(index + 1, value)?;
            }
            state.emitted.push_back((name, args));
            Ok(true)
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), lua_name(p)?);
    p.set(
        "debug",
        lua.create_function(move |_, message: String| {
            let mut state = lock(&state)?;
            if state.outgoing.len() < 256 {
                state.outgoing.push_back(Outbound::Debug {
                    resource: owner.clone(),
                    message,
                });
            }
            Ok(())
        })?,
    )
}

fn lua_name(p: &Table) -> mlua::Result<String> {
    p.get("name")
}

/// Settings, permissions, files, commands, JSON and hashes.
fn server(resource: &Resource, p: &Table, context: &Context) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let convars = Arc::clone(&context.convars);
    p.set(
        "setting",
        lua.create_function(move |_, name: String| {
            Ok(convars
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .get(&name)
                .cloned())
        })?,
    )?;
    let aces = Arc::clone(&context.aces);
    p.set(
        "allowed",
        lua.create_function(move |_, (principal, object): (String, String)| {
            if let Err(why) = crate::ace::check_principal(&principal) {
                return Ok((None, Some(why)));
            }
            if let Err(why) = crate::ace::check_object(&object) {
                return Ok((None, Some(why)));
            }
            let aces = aces
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            Ok((Some(aces.allowed(&[principal], &object)), None))
        })?,
    )?;
    let files = context.bundle.files.clone();
    p.set(
        "loadFile",
        lua.create_function(move |lua, path: String| {
            let path = path.trim_start_matches("./").replace('\\', "/");
            match files.get(&path) {
                Some(bytes) => Ok(Value::String(lua.create_string(bytes)?)),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    p.set(
        "registerCommand",
        lua.create_function(
            move |lua, (name, handler, restricted, spec): (String, Function, bool, Option<Table>)| {
                let name = name.trim_start_matches('/').to_owned();
                if name.is_empty()
                    || name.len() > 64
                    || name.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Ok((false, Some("a command name is one word of up to 64 bytes".to_owned())));
                }
                let spec = match spec {
                    None => None,
                    Some(table) => {
                        let spec: crate::CommandSpec = match lua.from_value(Value::Table(table)) {
                            Ok(spec) => spec,
                            Err(error) => {
                                return Ok((false, Some(format!("options: {}", crate::failure::message(&error)))));
                            }
                        };
                        if let Err(why) = spec.check() {
                            return Ok((false, Some(format!("{name}: {why}"))));
                        }
                        Some(spec)
                    }
                };
                let mut state = lock(&state)?;
                if state.commands.len() >= 64 && !state.commands.contains_key(&name) {
                    return Ok((false, Some("a resource has at most 64 commands".to_owned())));
                }
                state.hooked(&owner, crate::HookKind::Command, &name);
                match spec {
                    Some(spec) => state.specs.insert(name.clone(), spec),
                    None => state.specs.remove(&name),
                };
                state.commands.insert(name, (handler, restricted));
                Ok((true, None))
            },
        )?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    p.set(
        "reply",
        lua.create_function(move |_, (player, text): (u64, mlua::String)| {
            let text = text.to_string_lossy();
            let mut end = text.len().min(REPLY);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let mut state = lock(&state)?;
            if state.outgoing.len() >= 256 {
                return Ok(false);
            }
            state.outgoing.push_back(Outbound::Reply {
                resource: owner.clone(),
                player,
                text: text[..end].to_owned(),
            });
            Ok(true)
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    p.set(
        "runCommand",
        lua.create_function(move |_, line: String| {
            let line = line.trim().trim_start_matches('/');
            if line.is_empty() || line.len() > 1023 || line.chars().any(char::is_control) {
                return Ok((false, Some("one line of up to 1023 characters".to_owned())));
            }
            let mut state = lock(&state)?;
            if state.outgoing.len() >= 256 {
                return Ok((
                    false,
                    Some("too much is waiting to go out; run fewer at once".to_owned()),
                ));
            }
            state.outgoing.push_back(Outbound::Command {
                resource: owner.clone(),
                line: line.to_owned(),
                player: None,
            });
            Ok((true, None))
        })?,
    )?;
    pure(lua, p)
}

/// JSON and hashes, on both sides.
fn pure(lua: &Lua, p: &Table) -> mlua::Result<()> {
    p.set(
        "jsonEncode",
        lua.create_function(|lua, value: Value| {
            let encoded = lua
                .from_value::<serde_json::Value>(value)
                .map_err(|error| crate::failure::message(&error))
                .and_then(|value| serde_json::to_string(&value).map_err(|e| e.to_string()));
            Ok(match encoded {
                Ok(text) => (Some(text), None),
                Err(why) => (None, Some(why)),
            })
        })?,
    )?;
    p.set(
        "jsonDecode",
        lua.create_function(|lua, text: mlua::String| {
            match serde_json::from_slice::<serde_json::Value>(&text.as_bytes()) {
                Ok(value) => Ok((true, crate::to_lua(lua, &value)?)),
                Err(error) => Ok((false, Value::String(lua.create_string(error.to_string())?))),
            }
        })?,
    )?;
    p.set(
        "hashOf",
        lua.create_function(|_, name: mlua::String| {
            Ok(romevi_session::natives::joaat(&name.to_str()?))
        })?,
    )?;
    p.set(
        "modelKey",
        lua.create_function(|_, name: mlua::String| {
            Ok(romevi_session::natives::model_key(&name.to_str()?) as i64)
        })?,
    )
}

/// The class files a player's game runs too: the in-game API (5.2) is built on them and on
/// `ingame/api.lua`.
const IN_GAME_FILES: [&str; 5] = [
    "class.lua",
    "handler.lua",
    "hash.lua",
    "json.lua",
    "vectors.lua",
];

/// The in-game API's own file.
const IN_GAME_API: &str = include_str!("ingame/api.lua");

/// The primitives of a resource's Lua state in a player's game, for the in-game API: what the
/// helper needs, JSON, hashes and natives' names. `ingame/game.rs` adds the game's own.
pub(crate) fn install_game(resource: &Resource, name: &str) -> mlua::Result<Table> {
    let lua = &resource.vm.lua;
    let p = lua.create_table()?;
    lua.set_named_registry_value(PRIMITIVES, &p)?;
    // Every thread of an in-game function may wait; a handler that does is stopped there.
    let waiting = lua.create_table()?;
    let always = lua.create_table()?;
    always.set("__index", lua.create_function(|_, _: MultiValue| Ok(true))?)?;
    waiting.set_metatable(Some(always))?;
    p.set("waiting", waiting)?;
    let mark = lua.create_table()?;
    lua.set_named_registry_value(MARK, &mark)?;
    p.set("mark", mark)?;
    let hooks = lua.create_table()?;
    lua.set_named_registry_value(HOOKS, &hooks)?;
    p.set("hooks", hooks)?;
    p.set("name", name)?;
    p.set("stopping", false)?;
    p.set("quiet", crate::failure::QUIET)?;
    p.set("where", lua.create_function(caller)?)?;
    p.set("transfer", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    p.set("listen", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    let state = Arc::clone(&resource.state);
    p.set(
        "now",
        lua.create_function(move |_, ()| {
            i64::try_from(lock(&state)?.now.as_millis()).map_err(mlua::Error::external)
        })?,
    )?;
    part(lua, "the core's JSON and hashes", || pure(lua, &p))?;
    part(lua, "natives.rs", || crate::natives::common(lua, &p))?;
    Ok(p)
}

/// Run the in-game API's files in a game's Lua state, then the helper's `finish`.
pub(crate) fn load_game(resource: &Resource) -> mlua::Result<()> {
    let files: Vec<(&str, &str)> = IN_GAME_FILES
        .iter()
        .filter_map(|wanted| API_FILES.iter().find(|(name, _)| name == wanted).copied())
        .chain(std::iter::once(("ingame.lua", IN_GAME_API)))
        .collect();
    load_files(resource, &files)
}

/// Run the class files and the helper's `finish`: the classes become globals, and the record is
/// kept for [`Runtime::records`].
pub(crate) fn load(resource: &Resource) -> mlua::Result<()> {
    load_files(resource, API_FILES)
}

fn load_files(resource: &Resource, files: &[(&str, &str)]) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let p = primitives(lua)?;
    let api = lua.create_table()?;
    let run = |function: Function, args: MultiValue| -> mlua::Result<MultiValue> {
        let thread = lua.create_thread(function)?;
        let values = resource.vm.resume(&thread, args)?;
        if thread.status() == ThreadStatus::Resumable {
            return Err(mlua::Error::runtime("an API file waited while loading"));
        }
        Ok(values)
    };
    for (name, source) in files {
        let function = lua
            .load(*source)
            .set_name(format!("=api/{name}"))
            .set_mode(mlua::ChunkMode::Text)
            .into_function()?;
        run(
            function,
            MultiValue::from_vec(vec![Value::Table(api.clone()), Value::Table(p.clone())]),
        )?;
    }
    let finish: Function = api.get("finish")?;
    let record = run(finish, MultiValue::new())?;
    lua.set_named_registry_value(RECORD, record.front().cloned().unwrap_or(Value::Nil))?;
    api.set("finish", Value::Nil)?;
    lua.set_named_registry_value(API, api)
}

/// Run a script's top level as a thread. It may wait with `Thread.Wait` and `promise:Await`
/// (1.9): it goes on from the next tick while the resource's next script starts. Any other yield
/// at the top level is an error.
pub(crate) fn exec(
    resource: &Resource,
    bytes: &[u8],
    (name, path): (&str, &str),
    loaded: &Table,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let chunk = lua
        .load(bytes)
        .set_mode(mlua::ChunkMode::Text)
        .set_name(name)
        .into_function()?;
    // What the script returns is kept for `require` (`loaded`, by path), also when its top level
    // waits first: the wrapper is Lua, so it goes on when the script does. Its chunk's name
    // starts with `=api/`, so errors and tracebacks leave it out.
    let function: Function = lua
        .load(
            "local loaded, path, chunk = ...
             return function()
                 local value = chunk()
                 if value ~= nil then loaded[path] = value end
             end",
        )
        .set_name("=api/scripts")
        .call((loaded.clone(), path, chunk))?;
    let thread = lua.create_thread(function)?;
    waitable(lua, &thread)?;
    let values = resource.vm.resume(&thread, MultiValue::new())?;
    if thread.status() != ThreadStatus::Resumable {
        return Ok(());
    }
    let mark: Table = lua.named_registry_value(MARK)?;
    match values.get(1) {
        Some(Value::Table(table)) if *table == mark => {
            keep_waiting(&resource.state, thread, &values)
        }
        _ => Err(mlua::Error::runtime(
            "the top level of a script yielded: only Thread.Wait and promise:Await pause it",
        )),
    }
}

/// Run the handlers of hook `id` in one resource with `args`. Whether one refused (a hook that
/// asks), and the errors to log.
pub(crate) fn fire_hook(
    resource: &Resource,
    owner: &str,
    id: &str,
    args: MultiValue,
) -> (bool, Vec<String>) {
    let mut errors = Vec::new();
    match fire_in(resource, owner, id, args, &mut errors) {
        Ok(refused) => (refused, errors),
        Err(error) => {
            errors.push(crate::failure::with_traceback(owner, id, &error));
            (false, errors)
        }
    }
}

fn fire_in(
    resource: &Resource,
    owner: &str,
    id: &str,
    args: MultiValue,
    errors: &mut Vec<String>,
) -> mlua::Result<bool> {
    let lua = &resource.vm.lua;
    let hooks: Table = lua.named_registry_value(HOOKS)?;
    let Some(spec) = hooks.get::<Option<Table>>(id)? else {
        return Ok(false);
    };
    let flag = |name: &str| {
        spec.get::<Option<bool>>(name)
            .map(Option::unwrap_or_default)
    };
    let (asks, single, nowait) = (flag("asks")?, flag("single")?, flag("nowait")?);
    let args = match spec.get::<Option<Function>>("from")? {
        Some(from) => {
            let converted: MultiValue = from.call(args)?;
            if converted.is_empty() {
                return Ok(false);
            }
            converted
        }
        None => args,
    };
    let entries = spec
        .get::<Table>("entries")?
        .sequence_values::<Table>()
        .collect::<mlua::Result<Vec<_>>>()?;
    let p = primitives(lua)?;
    let mut refused = false;
    for entry in entries {
        if entry.get::<Option<bool>>("removed")?.unwrap_or_default() {
            continue;
        }
        if single
            && let Some(thread) = entry.get::<Option<Thread>>("thread")?
            && thread.status() == ThreadStatus::Resumable
        {
            continue;
        }
        let thread = lua.create_thread(entry.get::<Function>("fn")?)?;
        if nowait {
            p.set("stopping", true)?;
        } else {
            waitable(lua, &thread)?;
        }
        let result = resource.vm.resume(&thread, args.clone());
        if nowait {
            p.set("stopping", false)?;
        }
        match result {
            Err(error) => errors.push(crate::failure::with_traceback(owner, id, &error)),
            Ok(values) if thread.status() == ThreadStatus::Resumable => {
                if nowait {
                    errors.push(format!("{owner}/{id}: its handlers cannot wait"));
                    continue;
                }
                if single {
                    entry.set("thread", thread.clone())?;
                }
                if let Err(error) = keep_waiting(&resource.state, thread, &values) {
                    errors.push(crate::failure::in_handler(owner, id, &error));
                } else if asks {
                    let mut state = lock(&resource.state)?;
                    if state.outgoing.len() < 256 {
                        state.outgoing.push_back(Outbound::Debug {
                            resource: owner.to_owned(),
                            message: format!(
                                "{id}: a handler waited before it answered, so it allowed"
                            ),
                        });
                    }
                }
            }
            Ok(values) => {
                if asks && matches!(values.front(), Some(Value::Boolean(false))) {
                    refused = true;
                }
            }
        }
    }
    Ok(refused)
}

/// Run the timers of one resource that are due; the errors to log.
pub(crate) fn tick_timers(resource: &Resource, owner: &str) -> Vec<String> {
    let due = {
        let Ok(mut state) = resource.state.lock() else {
            return Vec::new();
        };
        let now = state.now;
        let mut due = Vec::new();
        state.timers.retain_mut(|timer| {
            if timer.due > now {
                return true;
            }
            let Some(every) = timer.every else {
                due.push((timer.id, timer.function.clone(), false));
                return false;
            };
            let busy = timer
                .thread
                .as_ref()
                .is_some_and(|thread| thread.status() == ThreadStatus::Resumable);
            if !busy {
                due.push((timer.id, timer.function.clone(), true));
            }
            timer.due = timer.due.saturating_add(every);
            if timer.due <= now {
                timer.due = now.saturating_add(every);
            }
            true
        });
        due
    };
    let lua = &resource.vm.lua;
    let mut errors = Vec::new();
    for (id, function, every) in due {
        let result = (|| {
            let thread = lua.create_thread(function)?;
            waitable(lua, &thread)?;
            let values = resource.vm.resume(&thread, MultiValue::new())?;
            if thread.status() == ThreadStatus::Resumable {
                if every
                    && let Ok(mut state) = resource.state.lock()
                    && let Some(timer) = state.timers.iter_mut().find(|timer| timer.id == id)
                {
                    timer.thread = Some(thread.clone());
                }
                keep_waiting(&resource.state, thread, &values)?;
            }
            Ok::<(), mlua::Error>(())
        })();
        if let Err(error) = result {
            errors.push(crate::failure::with_traceback(owner, "Timer", &error));
        }
    }
    errors
}

/// The record of what the class helper declared in `lua`.
pub(crate) fn record(lua: &Lua) -> mlua::Result<Vec<ClassRecord>> {
    let Some(table) = lua.named_registry_value::<Option<Table>>(RECORD)? else {
        return Ok(Vec::new());
    };
    table
        .sequence_values::<Table>()
        .map(|entry| {
            let entry = entry?;
            let hooks = entry
                .get::<Table>("hooks")?
                .sequence_values::<Table>()
                .map(|hook| {
                    let hook = hook?;
                    Ok((hook.get::<String>(1)?, hook.get::<bool>(2)?))
                })
                .collect::<mlua::Result<Vec<_>>>()?;
            Ok(ClassRecord {
                name: entry.get("name")?,
                kind: entry.get("kind")?,
                extends: entry.get("extends")?,
                global: entry.get("global")?,
                call: entry.get("call")?,
                functions: entry.get("functions")?,
                methods: entry.get("methods")?,
                properties: entry.get("properties")?,
                hooks,
            })
        })
        .collect()
}

impl Runtime {
    /// Whether any running resource has a handler for hook `id`: a hook nobody listens to need
    /// not be fired, nor its arguments made.
    pub fn listens_to(&self, id: &str) -> bool {
        self.resources.values().any(|resource| {
            resource
                .state
                .lock()
                .is_ok_and(|state| state.listening.contains_key(id))
        })
    }

    /// Fire hook `id` (`'Player.OnDied'`; a hook that takes a key before its handler,
    /// `'Nui.OnCallback <key>'`) with these arguments: in every resource that listens, in the
    /// order they started, the hook's `from` turns them into the handlers' arguments, and each
    /// handler runs as a thread. Whether it is allowed: false when a handler of a hook that asks
    /// returned false.
    pub fn fire(&mut self, id: &str, args: &[serde_json::Value]) -> bool {
        self.fire_with(id, |_, lua| {
            args.iter()
                .map(|arg| crate::to_lua(lua, arg))
                .collect::<mlua::Result<MultiValue>>()
        })
    }

    pub(crate) fn fire_with(
        &mut self,
        id: &str,
        mut args: impl FnMut(&str, &Lua) -> mlua::Result<MultiValue>,
    ) -> bool {
        let mut refused = false;
        let mut errors = Vec::new();
        for name in self.order.clone() {
            let Some(resource) = self.resources.get(&name) else {
                continue;
            };
            let listening = resource
                .state
                .lock()
                .is_ok_and(|state| state.listening.contains_key(id));
            if !listening {
                continue;
            }
            match args(&name, &resource.vm.lua) {
                Ok(values) => {
                    let (no, mut failed) = fire_hook(resource, &name, id, values);
                    refused |= no;
                    errors.append(&mut failed);
                }
                Err(error) => errors.push(crate::failure::with_traceback(&name, id, &error)),
            }
        }
        for error in errors {
            self.record(error);
        }
        !refused
    }

    /// What the class helper declared in running resource `name` (none: it is not running).
    pub fn records(&self, name: &str) -> Option<mlua::Result<Vec<ClassRecord>>> {
        self.resources
            .get(name)
            .map(|resource| record(&resource.vm.lua))
    }

    /// Before a tick's threads: the clock, the events emitted since the last tick, and
    /// `Server.OnTick`.
    pub(crate) fn before_tick(&mut self, now: Duration) {
        self.now = now;
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                state.now = now;
            }
        }
        self.deliver_events();
        let since = self.last_tick.map_or(now, |last| now.saturating_sub(last));
        if self.last_tick.is_none() || since >= TICK {
            self.last_tick = Some(now);
            if self.listens_to("Server.OnTick") {
                let ms = i64::try_from(since.as_millis()).unwrap_or(i64::MAX);
                self.fire_with("Server.OnTick", |_, _| {
                    Ok(MultiValue::from_vec(vec![Value::Integer(ms)]))
                });
            }
        }
    }

    /// Hand the events emitted since the last tick to the resources that hear them.
    fn deliver_events(&mut self) {
        let mut queued = Vec::new();
        for name in &self.order {
            if let Some(resource) = self.resources.get(name)
                && let Ok(mut state) = resource.state.lock()
            {
                for (event, args) in state.emitted.drain(..) {
                    queued.push((name.clone(), resource.vm.lua.clone(), event, args));
                }
            }
        }
        for (origin, origin_lua, event, args) in queued {
            let alive = self.exports.alive(&origin);
            self.fire_with(&format!("event {event}"), |target, lua| {
                let n: usize = args.get("n")?;
                let values = (1..=n)
                    .map(|index| args.raw_get::<Value>(index))
                    .collect::<mlua::Result<MultiValue>>()?;
                if target == origin {
                    return Ok(values);
                }
                let alive = alive
                    .clone()
                    .ok_or_else(|| mlua::Error::runtime("the event's resource stopped"))?;
                Transfer {
                    origin: &origin_lua,
                    target: lua,
                    alive,
                }
                .values(values)
            });
        }
    }

    /// `Resource.OnStarted` for resource `name`.
    pub(crate) fn started(&mut self, name: &str) {
        self.fire_with("Resource.OnStarted", |_, lua| {
            Ok(MultiValue::from_vec(vec![Value::String(
                lua.create_string(name)?,
            )]))
        });
    }

    /// `Resource.OnStopping` for resource `name`.
    pub(crate) fn stopping(&mut self, name: &str) {
        self.fire_with("Resource.OnStopping", |_, lua| {
            Ok(MultiValue::from_vec(vec![Value::String(
                lua.create_string(name)?,
            )]))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{API, HOOKS};
    use crate::{Outbound, Runtime, surface::bundle};
    use mlua::Table;

    fn runtime(scripts: &[(&str, &str)]) -> Runtime {
        let mut runtime = Runtime::new();
        for (name, script) in scripts {
            runtime
                .start(&bundle(
                    name,
                    &[("manifest.lua", "script 'main.lua'"), ("main.lua", script)],
                ))
                .unwrap();
        }
        runtime
    }

    /// Run `code` in resource `name` with the helper as `...`.
    fn with_api(runtime: &Runtime, name: &str, code: &str) {
        let lua = &runtime.resources[name].vm.lua;
        let api: Table = lua.named_registry_value(API).unwrap();
        lua.load(code).call::<()>(api).unwrap();
    }

    #[test]
    fn hooks_that_ask_hear_every_handler_and_a_waiting_one_allows() {
        let mut runtime = runtime(&[("one", ""), ("two", "")]);
        for name in ["one", "two"] {
            with_api(
                &runtime,
                name,
                r#"
                local api = ...
                api.Listen('Test.OnAsk', function(seat) heard = (heard or 0) + 1 return seat ~= -1 end)
                api.Listen('Test.OnAsk', function() Thread.Wait(10) return false end)
                "#,
            );
            let lua = &runtime.resources[name].vm.lua;
            let hooks: Table = lua.named_registry_value(HOOKS).unwrap();
            let spec: Table = hooks.get("Test.OnAsk").unwrap();
            spec.set("asks", true).unwrap();
            // What Rust passes becomes the handlers' arguments, once per resource.
            spec.set(
                "from",
                lua.load("return function(seat) return seat - 1 end")
                    .eval::<mlua::Function>()
                    .unwrap(),
            )
            .unwrap();
        }
        assert!(
            !runtime.fire("Test.OnAsk", &[serde_json::json!(0)]),
            "seat -1 refused"
        );
        assert!(runtime.fire("Test.OnAsk", &[serde_json::json!(1)]));
        for name in ["one", "two"] {
            let heard: i64 = runtime.resources[name]
                .vm
                .lua
                .globals()
                .get("heard")
                .unwrap();
            assert_eq!(heard, 2, "every handler ran");
        }
        assert!(runtime.drain().iter().any(|out| matches!(out,
                Outbound::Debug { message, .. } if message.contains("waited before it answered"))),);
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    #[test]
    fn one_object_per_thing_until_it_is_forgotten() {
        let runtime = runtime(&[("things", "")]);
        with_api(
            &runtime,
            "things",
            r#"
            local api = ...
            local Promise = api.Extend('Promise')
            local made = 0
            local function make(key) made = made + 1 return Promise:New(api.PromiseState()) end
            local a = Promise:Cached(3, make)
            assert(Promise:Cached(3, make) == a and made == 1)
            local keyed = { [a] = 'kept' }
            assert(keyed[Promise:Cached(3, make)] == 'kept')
            assert(Promise:Forget(3) == a and Promise:Forget(3) == nil)
            assert(Promise:Cached(3, make) ~= a and made == 2)
            assert(api.Is(a, 'Promise') and not api.Is({}, 'Promise') and api.ClassOf(a) == 'Promise')
            assert(api.Arg('X', 1, 2.0, 'integer') == 2 and math.type(api.Arg('X', 1, 2.0, 'integer')) == 'integer')
            assert(api.Arg('X', 1, nil, 'Vector3?') == nil)
            assert(not pcall(api.Arg, 'X', 1, 2.5, 'integer'))
            assert(api.AsVector(3, 'X', 1, { x = 1, y = 2, z = 3 }) == Vector3(1, 2, 3))
            "#,
        );
    }
}
