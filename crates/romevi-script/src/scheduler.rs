use crate::runtime::Resource;
use mlua::{Function, MultiValue, Thread, ThreadStatus, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) struct Task {
    thread: Thread,
    due: Duration,
}

pub(crate) fn install(resource: &Resource) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    for name in ["CreateThread", "SetTimeout"] {
        let state = Arc::clone(&resource.state);
        lua.globals().set(
            name,
            lua.create_function(move |lua, mut args: MultiValue| {
                let delay = if name == "SetTimeout" {
                    match args.pop_front() {
                        Some(Value::Integer(ms)) => {
                            u64::try_from(ms).map_err(mlua::Error::external)?
                        }
                        _ => return Err(mlua::Error::runtime("timeout milliseconds required")),
                    }
                } else {
                    0
                };
                let function = match args.pop_front() {
                    Some(Value::Function(f)) => f,
                    _ => return Err(mlua::Error::runtime("thread function required")),
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.tasks.len() >= 128 {
                    return Err(mlua::Error::runtime("thread limit"));
                }
                let due = state.now.saturating_add(Duration::from_millis(delay));
                state.tasks.push(Task {
                    thread: lua.create_thread(function)?,
                    due,
                });
                Ok(())
            })?,
        )?;
    }
    let wait: Function = lua
        .load("return function(ms) return coroutine.yield(ms or 0) end")
        .eval()?;
    lua.globals().set("Wait", wait.clone())?;
    let citizen: mlua::Table = lua.globals().get("Citizen")?;
    citizen.set("Wait", wait)?;
    citizen.set(
        "CreateThread",
        lua.globals().get::<Function>("CreateThread")?,
    )?;
    // The rest of FiveM's `Citizen` table, made of the above.
    lua.load(
        r#"
        SetTimeout = SetTimeout or function(ms, callback)
            CreateThread(function() Wait(ms) callback() end)
        end
        Citizen.SetTimeout = SetTimeout
        Citizen.Trace = function(text) print((tostring(text):gsub('\n$', ''))) end
        "#,
    )
    .set_name("=citizen")
    .exec()
}

pub(crate) fn tick(resource: &Resource, clock: (Duration, Instant)) -> Vec<mlua::Error> {
    let tasks = match resource.state.lock() {
        Ok(mut state) => {
            state.now = clock.0;
            std::mem::take(&mut state.tasks)
        }
        Err(error) => return vec![mlua::Error::runtime(error.to_string())],
    };
    let mut pending = Vec::new();
    let mut resumed = Vec::new();
    let mut errors = Vec::new();
    for mut task in tasks {
        if task.due > clock.0 || Instant::now() >= clock.1 {
            pending.push(task);
            continue;
        }
        match resource.vm.resume(&task.thread, MultiValue::new()) {
            Ok(values) if task.thread.status() == ThreadStatus::Resumable => {
                let delay = match values.front() {
                    Some(Value::Integer(ms)) => u64::try_from(*ms).ok(),
                    None | Some(Value::Nil) => Some(0),
                    _ => None,
                };
                match delay {
                    Some(delay) => {
                        task.due = clock.0.saturating_add(Duration::from_millis(delay));
                        resumed.push(task);
                    }
                    None => errors.push(mlua::Error::runtime(
                        "Wait requires nonnegative integer milliseconds",
                    )),
                }
            }
            Ok(_) => {}
            Err(error) => errors.push(error),
        }
    }
    match resource.state.lock() {
        Ok(mut state) => {
            pending.append(&mut resumed);
            pending.append(&mut state.tasks);
            if pending.len() > 128 {
                pending.truncate(128);
                errors.push(mlua::Error::runtime("thread limit"));
            }
            state.tasks = pending;
        }
        Err(error) => errors.push(mlua::Error::runtime(error.to_string())),
    }
    errors
}
