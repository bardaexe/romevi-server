// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Calls between resources (`Resource.Export`, `Resource.Import`): each resource's exports in
//! one registry, and values copied from one resource's Lua state into another's. Nothing here
//! keeps another resource's state alive: a stopped resource's state is freed, and whatever of it
//! others still hold refuses to run.
use crate::runtime::Resource;
use mlua::{Function, Lua, MultiValue, Table, Thread, ThreadStatus, Value, WeakLua};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

/// How deep a value crossing between resources may nest; deeper (a table that holds itself)
/// is refused.
const DEPTH: usize = 16;
/// The instructions a call across resources must leave of the budget: below this it counts
/// as having hit the instruction limit.
const BUDGET_FLOOR: usize = 1000;
/// The most exports one resource has.
const MAX_EXPORTS: usize = 128;

/// One running resource in the registry.
struct Endpoint {
    /// Its state, held weakly.
    lua: WeakLua,
    /// Its exports by name.
    functions: BTreeMap<String, Function>,
    /// True while it runs: proxies of its functions and calls of its exports check it.
    alive: Arc<AtomicBool>,
    /// Calls of its exports that wait, by id.
    waiting: BTreeMap<u64, Thread>,
    /// The last id given to a waiting call.
    next: u64,
}

/// Every running resource's exports; clones share one map.
#[derive(Clone, Default)]
pub(crate) struct ExportRegistry(Arc<Mutex<BTreeMap<String, Endpoint>>>);

impl ExportRegistry {
    fn lock(&self) -> mlua::Result<MutexGuard<'_, BTreeMap<String, Endpoint>>> {
        self.0
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))
    }

    /// Whether resource `name` is running: the flag its exports and callbacks check.
    pub fn alive(&self, name: &str) -> Option<Arc<AtomicBool>> {
        self.lock()
            .ok()?
            .get(name)
            .map(|endpoint| Arc::clone(&endpoint.alive))
    }

    /// Resource `name` stopped: whatever of it others hold refuses from now on.
    pub fn remove(&self, name: &str) -> mlua::Result<()> {
        // Taken out first: its functions and threads go after the lock is let go.
        let endpoint = self.lock()?.remove(name);
        if let Some(endpoint) = endpoint {
            endpoint.alive.store(false, Ordering::Relaxed);
        }
        Ok(())
    }
}

/// Resource `name` starts: it gets a fresh entry, with no exports yet.
pub(crate) fn register(
    resource: &Resource,
    name: &str,
    registry: &ExportRegistry,
) -> mlua::Result<()> {
    let endpoint = Endpoint {
        lua: resource.vm.lua.weak(),
        functions: BTreeMap::new(),
        alive: Arc::new(AtomicBool::new(true)),
        waiting: BTreeMap::new(),
        next: 0,
    };
    let replaced = registry.lock()?.insert(name.to_owned(), endpoint);
    drop(replaced);
    Ok(())
}

/// Values crossing from `origin`'s state into `target`'s. The functions among them become
/// proxies that check `alive`; a proxy's call runs for the target (`Resource.GetCaller`).
pub(crate) struct Transfer<'a> {
    pub origin: &'a Lua,
    pub target: &'a Lua,
    pub alive: Arc<AtomicBool>,
    /// The resources of `origin` and of `target`, by name.
    pub names: (&'a str, &'a str),
}

impl Transfer<'_> {
    pub fn values(&self, values: MultiValue) -> mlua::Result<MultiValue> {
        values
            .into_iter()
            .map(|value| self.value(value, 0))
            .collect()
    }

    /// An object of the API: its class gives plain values, the other side makes its own.
    fn object(&self, object: Table, depth: usize) -> mlua::Result<Value> {
        let outward: Function = self.origin.named_registry_value(crate::classes::OUTWARD)?;
        let parts: MultiValue = outward.call(object)?;
        let parts = parts
            .into_iter()
            .map(|v| self.value(v, depth + 1))
            .collect::<mlua::Result<MultiValue>>()?;
        let inward: Option<Function> = self.target.named_registry_value(crate::classes::INWARD)?;
        match inward {
            Some(inward) => inward.call(parts),
            None => Err(mlua::Error::runtime("unsupported export value")),
        }
    }

    /// One value as the target's own.
    fn value(&self, value: Value, depth: usize) -> mlua::Result<Value> {
        if depth > DEPTH {
            return Err(mlua::Error::runtime("export value nesting limit"));
        }
        match value {
            Value::Nil | Value::Boolean(_) | Value::Integer(_) | Value::Number(_) => Ok(value),
            Value::LightUserData(pointer) if pointer.0.is_null() => Ok(Value::Nil),
            Value::String(text) => Ok(Value::String(self.target.create_string(text.as_bytes())?)),
            Value::Table(table) => {
                let object = table
                    .metatable()
                    .map(|meta| meta.raw_get::<Value>("__class"))
                    .transpose()?
                    .is_some_and(|class| matches!(class, Value::String(_)));
                if object {
                    return self.object(table, depth);
                }
                let copy = self.target.create_table()?;
                table.for_each::<Value, Value>(|key, value| {
                    copy.raw_set(self.value(key, depth + 1)?, self.value(value, depth + 1)?)
                })?;
                Ok(Value::Table(copy))
            }
            Value::Function(function) => Ok(Value::Function(self.proxy(function)?)),
            _ => Err(mlua::Error::runtime("unsupported export value")),
        }
    }

    /// A function of the target's that calls `function` in the origin's state, while the
    /// resource `alive` stands for runs. The call runs on a thread of its own, marked as run
    /// for the target, which cannot wait (as a call from the host never could).
    fn proxy(&self, function: Function) -> mlua::Result<Function> {
        let origin = self.origin.weak();
        let alive = Arc::clone(&self.alive);
        let (from, to) = (self.names.0.to_owned(), self.names.1.to_owned());
        self.target
            .create_function(move |caller, args: MultiValue| {
                if !alive.load(Ordering::Relaxed) {
                    return Err(mlua::Error::runtime("export resource stopped"));
                }
                let Some(origin) = origin.try_upgrade() else {
                    return Err(mlua::Error::runtime("export callback resource stopped"));
                };
                let args = Transfer {
                    origin: caller,
                    target: &origin,
                    alive: Arc::clone(&alive),
                    names: (&to, &from),
                }
                .values(args)?;
                let thread = origin.create_thread(function.clone())?;
                crate::classes::resource::set_caller(&origin, &thread, &to)?;
                let results: MultiValue = thread.resume(args)?;
                if thread.status() == ThreadStatus::Resumable {
                    return Err(mlua::Error::runtime(
                        "attempt to yield across a C-call boundary",
                    ));
                }
                Transfer {
                    origin: &origin,
                    target: caller,
                    alive: Arc::clone(&alive),
                    names: (&from, &to),
                }
                .values(results)
            })
    }
}

/// The most calls of one resource's exports that wait at once.
const WAITING: usize = 128;

fn reply(
    lua: &Lua,
    status: &str,
    rest: impl IntoIterator<Item = Value>,
) -> mlua::Result<MultiValue> {
    let mut values = MultiValue::from_vec(vec![Value::String(lua.create_string(status)?)]);
    values.extend(rest);
    Ok(values)
}

fn failed(lua: &Lua, message: String) -> mlua::Result<MultiValue> {
    reply(lua, "error", [Value::String(lua.create_string(message)?)])
}

/// One step of a call of `resource`'s export, in the callee's own thread: `'done', ...` with its
/// results, `'wait', id, ms` when it waits (the caller waits too, then calls `resumeExport`), or
/// `'error', message`. The thread is resumed as it is, so the caller's instruction budget goes on.
fn step(
    (caller, calling): (&Lua, &str),
    (registry, resource): (&ExportRegistry, &str),
    (target, thread, alive): (&Lua, Thread, Arc<AtomicBool>),
    args: MultiValue,
    budget: &AtomicUsize,
) -> mlua::Result<MultiValue> {
    let result = thread.resume::<MultiValue>(args);
    if budget.load(Ordering::Relaxed) < BUDGET_FLOOR {
        return Err(mlua::Error::runtime("resource instruction limit"));
    }
    match result {
        Err(error) => failed(caller, crate::failure::message(&error)),
        Ok(values) if thread.status() == ThreadStatus::Resumable => {
            let Some(ms) = crate::classes::delay(&values) else {
                return failed(caller, format!("an export of '{resource}' yielded"));
            };
            let mut resources = registry.lock()?;
            let Some(endpoint) = resources.get_mut(resource) else {
                return failed(caller, format!("'{resource}' has stopped"));
            };
            if endpoint.waiting.len() >= WAITING {
                return failed(
                    caller,
                    format!("'{resource}' has 128 export calls waiting; wait for some first"),
                );
            }
            endpoint.next += 1;
            let id = endpoint.next;
            endpoint.waiting.insert(id, thread);
            let id = i64::try_from(id).map_err(mlua::Error::external)?;
            let ms = i64::try_from(ms).map_err(mlua::Error::external)?;
            reply(caller, "wait", [Value::Integer(id), Value::Integer(ms)])
        }
        Ok(values) => {
            let back = Transfer {
                origin: target,
                target: caller,
                alive,
                names: (resource, calling),
            }
            .values(values)?;
            reply(caller, "done", back)
        }
    }
}

/// `Resource.Export` and `Resource.Import`'s primitives.
pub(crate) fn primitives(
    primitives: &Table,
    lua: &Lua,
    owner: &str,
    registry: ExportRegistry,
    budget: Arc<AtomicUsize>,
) -> mlua::Result<()> {
    own_exports(primitives, lua, owner, &registry)?;
    call_export(primitives, (lua, owner), &registry, &budget)?;
    resumed_exports(primitives, (lua, owner), registry, budget)
}

/// `export`, `exportNames` and `ownExport`.
fn own_exports(
    primitives: &Table,
    lua: &Lua,
    owner: &str,
    registry: &ExportRegistry,
) -> mlua::Result<()> {
    let (exports, name) = (registry.clone(), owner.to_owned());
    primitives.set(
        "export",
        lua.create_function(move |_, (export, function): (String, Function)| {
            let mut resources = exports.lock()?;
            let Some(endpoint) = resources.get_mut(&name) else {
                return Ok((false, Some("the resource has stopped".to_owned())));
            };
            if endpoint.functions.len() >= MAX_EXPORTS && !endpoint.functions.contains_key(&export)
            {
                return Ok((false, Some("a resource has at most 128 exports".to_owned())));
            }
            endpoint.functions.insert(export, function);
            Ok((true, None))
        })?,
    )?;
    let exports = registry.clone();
    primitives.set(
        "exportNames",
        lua.create_function(move |_, resource: String| {
            let resources = exports.lock()?;
            Ok(resources
                .get(&resource)
                .filter(|endpoint| {
                    endpoint.alive.load(Ordering::Relaxed) && endpoint.lua.try_upgrade().is_some()
                })
                .map(|endpoint| endpoint.functions.keys().cloned().collect::<Vec<_>>()))
        })?,
    )?;
    let (exports, name) = (registry.clone(), owner.to_owned());
    primitives.set(
        "ownExport",
        lua.create_function(move |_, export: String| {
            Ok(exports
                .lock()?
                .get(&name)
                .and_then(|endpoint| endpoint.functions.get(&export).cloned()))
        })?,
    )?;
    Ok(())
}

/// `callExport`: the export's thread runs for `owner`, the calling resource.
fn call_export(
    primitives: &Table,
    (lua, owner): (&Lua, &str),
    registry: &ExportRegistry,
    budget: &Arc<AtomicUsize>,
) -> mlua::Result<()> {
    let (exports, limit, calling) = (registry.clone(), Arc::clone(budget), owner.to_owned());
    primitives.set(
        "callExport",
        lua.create_function(
            move |caller, (resource, export, args): (String, String, MultiValue)| {
                let found = {
                    let resources = exports.lock()?;
                    resources.get(&resource).and_then(|endpoint| {
                        Some((
                            endpoint.lua.try_upgrade()?,
                            endpoint.functions.get(&export).cloned(),
                            Arc::clone(&endpoint.alive),
                        ))
                    })
                };
                let Some((target, function, alive)) = found else {
                    return failed(caller, format!("'{resource}' is not running"));
                };
                let Some(function) = function else {
                    return failed(caller, format!("'{resource}' has no export '{export}'"));
                };
                let args = Transfer {
                    origin: caller,
                    target: &target,
                    alive: Arc::clone(&alive),
                    names: (&calling, &resource),
                }
                .values(args)?;
                let thread = target.create_thread(function)?;
                crate::classes::waitable(&target, &thread)?;
                crate::classes::resource::set_caller(&target, &thread, &calling)?;
                step(
                    (caller, &calling),
                    (&exports, &resource),
                    (&target, thread, alive),
                    args,
                    &limit,
                )
            },
        )?,
    )?;
    Ok(())
}

/// `resumeExport` and `abandonExport`.
fn resumed_exports(
    primitives: &Table,
    (lua, owner): (&Lua, &str),
    registry: ExportRegistry,
    budget: Arc<AtomicUsize>,
) -> mlua::Result<()> {
    let (exports, calling) = (registry.clone(), owner.to_owned());
    primitives.set(
        "resumeExport",
        lua.create_function(move |caller, (resource, id): (String, u64)| {
            let parked = {
                let mut resources = exports.lock()?;
                resources.get_mut(&resource).and_then(|endpoint| {
                    let thread = endpoint.waiting.remove(&id)?;
                    Some((
                        endpoint.lua.try_upgrade()?,
                        thread,
                        Arc::clone(&endpoint.alive),
                    ))
                })
            };
            let Some((target, thread, alive)) = parked else {
                return failed(
                    caller,
                    format!("'{resource}' stopped while its export was waiting"),
                );
            };
            step(
                (caller, &calling),
                (&exports, &resource),
                (&target, thread, alive),
                MultiValue::new(),
                &budget,
            )
        })?,
    )?;
    primitives.set(
        "abandonExport",
        lua.create_function(move |_, (resource, id): (String, u64)| {
            if let Some(endpoint) = registry.lock()?.get_mut(&resource) {
                endpoint.waiting.remove(&id);
            }
            Ok(())
        })?,
    )
}
