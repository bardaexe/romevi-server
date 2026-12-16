// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Hooks and events (`api/event.lua`, `api/handler.lua`): firing them from Rust, each handler
//! as a thread of its own.

use super::*;
use crate::{
    exports::Transfer,
    runtime::{Outbound, Resource, Runtime},
};
use mlua::{Function, Lua, MultiValue, Table, Thread, ThreadStatus, Value};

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

pub(super) fn fire_in(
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
    let primitives = primitives(lua)?;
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
        let (thread, result) = run_entry(resource, &primitives, &entry, args.clone(), nowait)?;
        match result {
            Err(error) => errors.push(crate::failure::with_traceback(owner, id, &error)),
            Ok(values) if thread.status() == ThreadStatus::Resumable => waited(
                resource,
                (owner, id),
                &entry,
                thread,
                &values,
                (asks, single, nowait),
                errors,
            )?,
            Ok(values) => {
                if asks && matches!(values.front(), Some(Value::Boolean(false))) {
                    refused = true;
                }
            }
        }
    }
    Ok(refused)
}

/// Runs one handler on its own thread; a hook that may not wait runs it as if stopping.
fn run_entry(
    resource: &Resource,
    primitives: &Table,
    entry: &Table,
    args: MultiValue,
    nowait: bool,
) -> mlua::Result<(Thread, mlua::Result<MultiValue>)> {
    let lua = &resource.vm.lua;
    let thread = lua.create_thread(entry.get::<Function>("fn")?)?;
    if nowait {
        primitives.set("stopping", true)?;
    } else {
        waitable(lua, &thread)?;
    }
    let result = resource.vm.resume(&thread, args);
    if nowait {
        primitives.set("stopping", false)?;
    }
    Ok((thread, result))
}

/// A handler that waited: kept waiting (and, for a single hook, kept as its entry's thread);
/// a hook that may not wait or that asks says so.
fn waited(
    resource: &Resource,
    (owner, id): (&str, &str),
    entry: &Table,
    thread: Thread,
    values: &MultiValue,
    (asks, single, nowait): (bool, bool, bool),
    errors: &mut Vec<String>,
) -> mlua::Result<()> {
    if nowait {
        errors.push(format!("{owner}/{id}: its handlers cannot wait"));
        return Ok(());
    }
    if single {
        entry.set("thread", thread.clone())?;
    }
    if let Err(error) = keep_waiting(&resource.state, thread, values) {
        errors.push(crate::failure::in_handler(owner, id, &error));
    } else if asks {
        let mut state = lock(&resource.state)?;
        if state.outgoing.len() < crate::runtime::RESOURCE_QUEUE {
            state.outgoing.push_back(Outbound::Debug {
                resource: owner.to_owned(),
                message: format!("{id}: a handler waited before it answered, so it allowed"),
            });
        }
    }
    Ok(())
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

    /// Hand the events emitted since the last tick to the resources that hear them.
    pub(super) fn deliver_events(&mut self) {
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
