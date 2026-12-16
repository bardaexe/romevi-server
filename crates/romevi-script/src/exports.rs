// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::runtime::Resource; // B-g stub
use mlua::{Function, Lua, MultiValue, Table, Thread, ThreadStatus, Value, WeakLua};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
struct Endpoint { lua: WeakLua, functions: BTreeMap<String, Function>, alive: Arc<AtomicBool>, waiting: BTreeMap<u64, Thread>, next: u64 } // B-g §4.1 Endpoint
#[derive(Clone, Default)] pub(crate) struct ExportRegistry(Arc<Mutex<BTreeMap<String, Endpoint>>>); // B-g §4.2 ExportRegistry
impl ExportRegistry { // B-g stub
    fn lock(&self) -> mlua::Result<MutexGuard<'_, BTreeMap<String, Endpoint>>> { todo!("B-g §4.2 lock") }

    /// Whether resource `name` is running: the flag its exports and callbacks check.
    pub fn alive(&self, name: &str) -> Option<Arc<AtomicBool>> {
        self.lock()
            .ok()?
            .get(name)
            .map(|endpoint| Arc::clone(&endpoint.alive))
    }

    pub fn remove(&self, name: &str) -> mlua::Result<()> { todo!("B-g §4.3 remove") }
} // B-g stub
pub(crate) fn register(resource: &Resource, name: &str, registry: &ExportRegistry) -> mlua::Result<()> { todo!("B-g §4.4 register") }
pub(crate) struct Transfer<'a> { pub origin: &'a Lua, pub target: &'a Lua, pub alive: Arc<AtomicBool> } // B-g §4.5 Transfer
impl Transfer<'_> { // B-g stub
    pub fn values(&self, values: MultiValue) -> mlua::Result<MultiValue> { todo!("B-g §4.6 values") }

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

    fn value(&self, value: Value, depth: usize) -> mlua::Result<Value> { todo!("B-g §4.7 value") }
} // B-g stub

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
    caller: &Lua,
    (registry, resource): (&ExportRegistry, &str),
    (target, thread, alive): (&Lua, Thread, Arc<AtomicBool>),
    args: MultiValue,
    budget: &AtomicUsize,
) -> mlua::Result<MultiValue> {
    let result = thread.resume::<MultiValue>(args);
    if budget.load(Ordering::Relaxed) < 1000 {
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
            }
            .values(values)?;
            reply(caller, "done", back)
        }
    }
}

/// `Resource.Export` and `Resource.Import`'s primitives.
pub(crate) fn primitives(
    p: &Table,
    lua: &Lua,
    owner: &str,
    registry: ExportRegistry,
    budget: Arc<AtomicUsize>,
) -> mlua::Result<()> {
    let (exports, name) = (registry.clone(), owner.to_owned());
    p.set(
        "export",
        lua.create_function(move |_, (export, function): (String, Function)| {
            let mut resources = exports.lock()?;
            let Some(endpoint) = resources.get_mut(&name) else {
                return Ok((false, Some("the resource has stopped".to_owned())));
            };
            if endpoint.functions.len() >= 128 && !endpoint.functions.contains_key(&export) {
                return Ok((false, Some("a resource has at most 128 exports".to_owned())));
            }
            endpoint.functions.insert(export, function);
            Ok((true, None))
        })?,
    )?;
    let exports = registry.clone();
    p.set(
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
    p.set(
        "ownExport",
        lua.create_function(move |_, export: String| {
            Ok(exports
                .lock()?
                .get(&name)
                .and_then(|endpoint| endpoint.functions.get(&export).cloned()))
        })?,
    )?;
    let (exports, limit) = (registry.clone(), Arc::clone(&budget));
    p.set(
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
                }
                .values(args)?;
                let thread = target.create_thread(function)?;
                crate::classes::waitable(&target, &thread)?;
                step(
                    caller,
                    (&exports, &resource),
                    (&target, thread, alive),
                    args,
                    &limit,
                )
            },
        )?,
    )?;
    let exports = registry.clone();
    p.set(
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
                caller,
                (&exports, &resource),
                (&target, thread, alive),
                MultiValue::new(),
                &budget,
            )
        })?,
    )?;
    p.set(
        "abandonExport",
        lua.create_function(move |_, (resource, id): (String, u64)| {
            if let Some(endpoint) = registry.lock()?.get_mut(&resource) {
                endpoint.waiting.remove(&id);
            }
            Ok(())
        })?,
    )
}
