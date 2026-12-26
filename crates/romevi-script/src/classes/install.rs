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

use super::*;
use crate::{
    runtime::{Resource, Runtime, State},
    surface::ClassRecord,
};
use mlua::{Function, Lua, MultiValue, Table, ThreadStatus, Value};
use romevi_session::resource::cache::CachedResource;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, atomic::AtomicUsize},
    time::Duration,
};

/// The primitives table `P` of a resource.
pub(super) const PRIMITIVES: &str = "romevi.primitives";
/// The helper `api` of a resource, for the runtime's own tests.
pub(super) const API: &str = "romevi.api";
/// Threads that may wait: keys of a table with weak keys.
pub(super) const WAITING: &str = "romevi.waiting";
/// What `Thread.Wait` yields after the milliseconds, so the top level of a script can tell it
/// from a bare `coroutine.yield`.
pub(super) const MARK: &str = "romevi.mark";
/// Hooks by id: `{ asks, from, single, nowait, entries = { { fn = handler }... } }`.
pub(super) const HOOKS: &str = "romevi.hooks";
/// What `api.finish` returned.
pub(super) const RECORD: &str = "romevi.record";
/// The helper's functions that take an object across to another resource (exports.rs).
pub(crate) const OUTWARD: &str = "romevi.outward";
pub(crate) const INWARD: &str = "romevi.inward";
/// The most threads (waiting handlers included) and timers a resource has.
pub(crate) const THREADS: usize = 128;
/// The most events waiting for the next tick.
pub(super) const EMITTED: usize = 256;
/// The most bytes of a command's answer (what its handler returned); the rest is cut.
pub(super) const REPLY: usize = 2048;
/// `Server.OnTick` fires at most 100 times a second.
pub(super) const TICK: Duration = Duration::from_millis(10);

/// A resource's primitives table: the server's initializer (`Runtime::configure`) adds its own
/// to it, for the class files to build on. Only server resources have one.
pub fn primitives(lua: &Lua) -> mlua::Result<Table> {
    lua.named_registry_value(PRIMITIVES)
}

/// Who set each name of `P` (debug builds only): [`part`]'s record.
pub(super) const OWNERS: &str = "romevi.primitives.owners";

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
    let Ok(primitives) = primitives(lua) else {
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
    let before: Vec<(Value, Value)> = primitives.pairs().collect::<mlua::Result<_>>()?;
    for (key, _) in &before {
        if owners.raw_get::<Value>(key.clone())?.is_nil() {
            owners.raw_set(key.clone(), "the core")?;
        }
    }
    install()?;
    for (key, value) in &before {
        if primitives.raw_get::<Value>(key.clone())? != *value {
            let first: String = owners.raw_get(key.clone())?;
            return Err(mlua::Error::runtime(format!(
                "P.{}: {owner} replaced what {first} set; a part of the API must not take another's name",
                key.to_string()?
            )));
        }
    }
    for pair in primitives.pairs::<Value, Value>() {
        let (key, _) = pair?;
        if owners.raw_get::<Value>(key.clone())?.is_nil() {
            owners.raw_set(key, owner)?;
        }
    }
    Ok(())
}

pub(crate) struct Context<'a> {
    pub name: &'a str,
    pub bundle: &'a CachedResource,
    pub convars: crate::Convars,
    pub aces: crate::ace::Aces,
    pub exports: crate::exports::ExportRegistry,
    pub budget: Arc<AtomicUsize>,
}

pub(super) fn lock(state: &Arc<Mutex<State>>) -> mlua::Result<MutexGuard<'_, State>> {
    state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// The core primitives of a server resource.
pub(crate) fn install(resource: &Resource, context: Context) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let primitives = lua.create_table()?;
    lua.set_named_registry_value(PRIMITIVES, &primitives)?;
    core(lua, &primitives, context.name)?;
    primitives.set("quiet", crate::failure::QUIET)?;
    crate::sandbox::give_api_functions(lua, &primitives)?;
    part(lua, "the core's threads", || threads(resource, &primitives))?;
    part(lua, "the core's server", || {
        server(resource, &primitives, &context)
    })?;
    // Natives and in-game functions (streams 3e and 3f).
    part(lua, "natives.rs", || {
        crate::natives::primitives(resource, &primitives, context.name)
    })?;
    part(lua, "ingame/server.rs", || {
        crate::ingame::server::primitives(resource, &primitives, context.name)
    })?;
    // Web, pages, presence and profiles (stream 3d).
    part(lua, "http.rs", || {
        crate::http::primitives(resource, &primitives)
    })?;
    part(lua, "nui.rs", || {
        crate::nui::primitives(resource, &primitives)
    })?;
    part(lua, "presence.rs", || {
        crate::presence::primitives(resource, &primitives)
    })?;
    part(lua, "profiles.rs", || {
        crate::profiles::primitives(resource, &primitives)
    })?;
    part(lua, "photo.rs", || {
        crate::classes::photo::primitives(resource, &primitives)
    })?;
    part(lua, "recording.rs", || {
        crate::classes::recording::primitives(resource, &primitives)
    })?;
    // Players, fights, the world and streets (stream 3a).
    part(lua, "players.rs", || {
        crate::players::primitives(
            resource,
            &primitives,
            context.name,
            Arc::clone(&context.aces),
        )
    })?;
    part(lua, "area.rs", || {
        crate::classes::area::primitives(resource, &primitives)
    })?;
    part(lua, "vehicle.rs", || {
        crate::classes::vehicle::primitives(resource, &primitives)
    })?;
    part(lua, "exports.rs", || {
        crate::exports::primitives(
            &primitives,
            lua,
            context.name,
            context.exports.clone(),
            Arc::clone(&context.budget),
        )
    })?;
    part(lua, "resource.rs", || {
        crate::classes::resource::primitives(&primitives, lua)
    })
}

/// The registry's tables and the core's own fields: what every part below reads.
fn core(lua: &Lua, primitives: &Table, name: &str) -> mlua::Result<()> {
    let waiting = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.set("__mode", "k")?;
    waiting.set_metatable(Some(weak))?;
    lua.set_named_registry_value(WAITING, &waiting)?;
    primitives.set("waiting", waiting)?;
    let mark = lua.create_table()?;
    lua.set_named_registry_value(MARK, &mark)?;
    primitives.set("mark", mark)?;
    let hooks = lua.create_table()?;
    lua.set_named_registry_value(HOOKS, &hooks)?;
    primitives.set("hooks", hooks)?;
    primitives.set("name", name)?;
    primitives.set("stopping", false)?;
    primitives.set("where", lua.create_function(caller)?)?;
    primitives.set("traceback", lua.create_function(traceback)?)?;
    primitives.set(
        "transfer",
        lua.create_function(|lua, (outward, inward): (Function, Function)| {
            lua.set_named_registry_value(OUTWARD, outward)?;
            lua.set_named_registry_value(INWARD, inward)
        })?,
    )?;
    Ok(())
}

pub(super) fn lua_name(primitives: &Table) -> mlua::Result<String> {
    primitives.get("name")
}

/// JSON and hashes, on both sides.
pub(super) fn pure(lua: &Lua, primitives: &Table) -> mlua::Result<()> {
    primitives.set(
        "jsonEncode",
        lua.create_function(|lua, value: Value| {
            let encoded = crate::from_lua::<serde_json::Value>(lua, value)
                .map_err(|error| crate::failure::message(&error))
                .and_then(|value| serde_json::to_string(&value).map_err(|e| e.to_string()));
            Ok(match encoded {
                Ok(text) => (Some(text), None),
                Err(why) => (None, Some(why)),
            })
        })?,
    )?;
    primitives.set(
        "jsonDecode",
        lua.create_function(|lua, text: mlua::String| {
            match serde_json::from_slice::<serde_json::Value>(&text.as_bytes()) {
                Ok(value) => Ok((true, crate::to_lua(lua, &value)?)),
                Err(error) => Ok((false, Value::String(lua.create_string(error.to_string())?))),
            }
        })?,
    )?;
    primitives.set(
        "hashOf",
        lua.create_function(|_, name: mlua::String| Ok(romevi_natives::joaat(&name.to_str()?)))?,
    )?;
    primitives.set(
        "modelKey",
        lua.create_function(|_, name: mlua::String| {
            Ok(romevi_natives::model_key(&name.to_str()?) as i64)
        })?,
    )?;
    primitives.set(
        "textureKey",
        lua.create_function(|_, name: mlua::String| {
            Ok(romevi_natives::texture_key(&name.to_str()?) as i64)
        })?,
    )
}

/// Run the class files and the helper's `finish`: the classes become globals, and the record is
/// kept for [`Runtime::records`].
pub(crate) fn load(resource: &Resource) -> mlua::Result<()> {
    load_files(resource, API_FILES)
}

/// The API's files compiled so far, by name and by where their source lies in the program.
type CompiledFiles = HashMap<(&'static str, usize), Arc<romevi_pluto::Compiled>>;

/// The API file `name`, compiled the first time the process asks for it: every resource loads the
/// same files, and compiling them is most of what a resource's start takes. They are compiled in
/// Pluto's default mode, whatever the resource's: they name nothing after a keyword.
fn compiled(name: &'static str, source: &'static str) -> mlua::Result<Arc<romevi_pluto::Compiled>> {
    static FILES: LazyLock<Mutex<CompiledFiles>> = LazyLock::new(Mutex::default);
    let key = (name, source.as_ptr().addr());
    let files = || FILES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(file) = files().get(&key) {
        return Ok(Arc::clone(file));
    }
    // Not under the lock: two threads at once compile it twice, which does no harm.
    let file = Arc::new(romevi_pluto::Compiled::new(
        source,
        &format!("=api/{name}"),
    )?);
    files().insert(key, Arc::clone(&file));
    Ok(file)
}

pub(super) fn load_files(
    resource: &Resource,
    files: &[(&'static str, &'static str)],
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let primitives = primitives(lua)?;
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
        let function = compiled(name, source)?.function(lua)?;
        run(
            function,
            MultiValue::from_vec(vec![
                Value::Table(api.clone()),
                Value::Table(primitives.clone()),
            ]),
        )?;
    }
    let finish: Function = api.get("finish")?;
    let record = run(finish, MultiValue::new())?;
    lua.set_named_registry_value(RECORD, record.front().cloned().unwrap_or(Value::Nil))?;
    api.set("finish", Value::Nil)?;
    lua.set_named_registry_value(API, api)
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
    /// What the class helper declared in running resource `name` (none: it is not running).
    pub fn records(&self, name: &str) -> Option<mlua::Result<Vec<ClassRecord>>> {
        self.resources
            .get(name)
            .map(|resource| record(&resource.vm.lua))
    }
}
