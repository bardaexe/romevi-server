// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Threads: every top level, handler and timer runs as a Lua thread that may wait; what a
//! thread is waiting for, where it was called from, and what failed in it.

use super::*;
use crate::{
    runtime::{Outbound, Resource, State},
    scheduler::Task,
};
use mlua::{Function, Lua, MultiValue, Table, Thread, ThreadStatus, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// The unhandled rejections told one by one in a tick; the rest are counted.
const REJECTIONS_SHOWN: usize = 8;

/// The `due` of a parked thread (`api.Park`: `promise:Await`, `task:Await`, an awaited native):
/// never, until what it waits for wakes it (`P.wake`, [`crate::scheduler::wake`]). Only ever
/// compared with the clock, never added to.
pub(crate) const PARKED: Duration = Duration::MAX;

/// The token a parked thread yields as its third value (`P.park`): userdata only the runtime
/// makes, so a script's own `coroutine.yield` cannot park a thread forever.
struct ParkToken;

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

/// Whether a thread that yielded `values` parked (`api.Park`): it yielded the runtime's token
/// third. Its first value is 0, so [`delay`] reads it as a wait for the next tick.
pub(crate) fn parked(values: &MultiValue) -> bool {
    matches!(values.get(2), Some(Value::UserData(token)) if token.is::<ParkToken>())
}

/// When a thread that yielded `values` at `now` goes on: [`PARKED`] when it parked, else after
/// the milliseconds it asked for; none when it asked for no valid wait.
pub(crate) fn due_after(values: &MultiValue, now: Duration) -> Option<Duration> {
    if parked(values) {
        return Some(PARKED);
    }
    delay(values).map(|ms| now.saturating_add(Duration::from_millis(ms)))
}

/// A thread that yielded `values` waits as a task of the resource.
pub(crate) fn keep_waiting(
    state: &Arc<Mutex<State>>,
    thread: Thread,
    values: &MultiValue,
) -> mlua::Result<()> {
    let mut state = lock(state)?;
    let due = due_after(values, state.now)
        .ok_or_else(|| mlua::Error::runtime("Wait requires nonnegative integer milliseconds"))?;
    if state.tasks.len() >= THREADS {
        return Err(mlua::Error::runtime(
            "thread limit: a resource has at most 128 threads, waiting handlers and timers included",
        ));
    }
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
        let primitives: Table = lua.named_registry_value(PRIMITIVES)?;
        // Nearly every tick rejects nothing: no thread is made to hear that.
        if !primitives
            .raw_get::<Option<bool>>("rejected")?
            .unwrap_or(false)
        {
            return Ok(Vec::new());
        }
        let Ok(check) = primitives.get::<Function>("unhandledRejections") else {
            return Ok(Vec::new());
        };
        let thread = lua.create_thread(check)?;
        let found = resource.vm.resume(&thread, MultiValue::new())?;
        let Some(Value::Table(list)) = found.into_iter().next() else {
            return Ok(Vec::new());
        };
        let mut errors = Vec::new();
        let total = list.raw_len();
        for item in list.sequence_values::<Table>().take(REJECTIONS_SHOWN) {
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
        if total > REJECTIONS_SHOWN {
            errors.push(format!(
                "{owner}/unhandled rejection: {} more rejections nobody handled this tick",
                total - REJECTIONS_SHOWN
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

/// Hooks, threads, timers and events.
pub(super) fn threads(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    listen_and_spawn(resource, primitives)?;
    park_and_wake(resource, primitives)?;
    timer_calls(resource, primitives)?;
    emit_and_debug(resource, primitives)
}

/// `listen` and `spawn`.
fn listen_and_spawn(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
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
    primitives.set(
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
    Ok(())
}

/// `park`, the token a parked thread yields, and `wake(thread)`, which wakes it.
fn park_and_wake(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    primitives.set("park", lua.create_any_userdata(ParkToken)?)?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "wake",
        lua.create_function(move |_, thread: Thread| {
            crate::scheduler::wake(&mut *lock(&state)?, thread);
            Ok(())
        })?,
    )
}

/// `timer`, `cancelTimer`, `timerActive`, `now` and `serverNow`.
fn timer_calls(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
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
    primitives.set(
        "cancelTimer",
        lua.create_function(move |_, id: u64| {
            let mut state = lock(&state)?;
            let before = state.timers.len();
            state.timers.retain(|timer| timer.id != id);
            Ok(state.timers.len() != before)
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "timerActive",
        lua.create_function(move |_, id: u64| {
            Ok(lock(&state)?.timers.iter().any(|timer| timer.id == id))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "now",
        lua.create_function(move |_, ()| {
            i64::try_from(lock(&state)?.now.as_millis()).map_err(mlua::Error::external)
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "serverNow",
        lua.create_function(move |_, ()| {
            let (clock, now) = {
                let state = lock(&state)?;
                (state.server_clock.clone(), state.now)
            };
            // The host's clock is read outside the resource's lock; the runtime's own wraps alike.
            Ok(clock.map_or(now.as_millis() as u32, |clock| clock()))
        })?,
    )?;
    Ok(())
}

/// `emit` and `debug`.
fn emit_and_debug(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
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
    let (state, owner) = (Arc::clone(&resource.state), lua_name(primitives)?);
    primitives.set(
        "debug",
        lua.create_function(move |_, message: String| {
            let mut state = lock(&state)?;
            if state.outgoing.len() < crate::runtime::RESOURCE_QUEUE {
                state.outgoing.push_back(Outbound::Debug {
                    resource: owner.clone(),
                    message,
                });
            }
            Ok(())
        })?,
    )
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
        .into_function()
        .map_err(|error| crate::failure::explain_syntax(error, bytes, resource.vm.compatible()))?;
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
