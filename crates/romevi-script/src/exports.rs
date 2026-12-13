use crate::runtime::Resource;
use mlua::{Function, Lua, MultiValue, Table, Thread, ThreadStatus, Value, WeakLua};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

struct Endpoint {
    lua: WeakLua,
    functions: BTreeMap<String, Function>,
    alive: Arc<AtomicBool>,
    /// Calls of its exports (`Resource.Import`) that wait, by id: the caller waits with them.
    waiting: BTreeMap<u64, Thread>,
    next: u64,
}
#[derive(Clone, Default)]
pub(crate) struct ExportRegistry(Arc<Mutex<BTreeMap<String, Endpoint>>>);
impl ExportRegistry {
    fn lock(&self) -> mlua::Result<MutexGuard<'_, BTreeMap<String, Endpoint>>> {
        self.0
            .lock()
            .map_err(|e| mlua::Error::runtime(e.to_string()))
    }

    /// Whether resource `name` is running: the flag its exports and callbacks check.
    pub fn alive(&self, name: &str) -> Option<Arc<AtomicBool>> {
        self.lock()
            .ok()?
            .get(name)
            .map(|endpoint| Arc::clone(&endpoint.alive))
    }

    pub fn remove(&self, name: &str) -> mlua::Result<()> {
        if let Some(endpoint) = self
            .0
            .lock()
            .map_err(|e| mlua::Error::runtime(e.to_string()))?
            .remove(name)
        {
            endpoint.alive.store(false, Ordering::Relaxed);
        }
        Ok(())
    }
}
pub(crate) fn install(
    resource: &Resource,
    name: &str,
    registry: ExportRegistry,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    registry
        .0
        .lock()
        .map_err(|e| mlua::Error::runtime(e.to_string()))?
        .insert(
            name.into(),
            Endpoint {
                lua: lua.weak(),
                functions: BTreeMap::new(),
                alive: Arc::new(AtomicBool::new(true)),
                waiting: BTreeMap::new(),
                next: 0,
            },
        );
    let owner = name.to_owned();
    let register = registry.clone();
    lua.globals().set(
        "__registerExport",
        lua.create_function(move |_, (name, function): (String, Function)| {
            let mut resources = register
                .0
                .lock()
                .map_err(|e| mlua::Error::runtime(e.to_string()))?;
            let endpoint = resources
                .get_mut(&owner)
                .ok_or_else(|| mlua::Error::runtime("resource stopped"))?;
            if endpoint.functions.len() >= 128 {
                return Err(mlua::Error::runtime("export limit"));
            }
            endpoint.functions.insert(name, function);
            Ok(())
        })?,
    )?;
    lua.globals().set(
        "__callExport",
        lua.create_function(
            move |lua, (resource, name, values): (String, String, MultiValue)| {
                let (target, function, alive) = {
                    let resources = registry
                        .0
                        .lock()
                        .map_err(|e| mlua::Error::runtime(e.to_string()))?;
                    let endpoint = resources
                        .get(&resource)
                        .ok_or_else(|| mlua::Error::runtime("export resource unavailable"))?;
                    (
                        endpoint
                            .lua
                            .try_upgrade()
                            .ok_or_else(|| mlua::Error::runtime("export resource stopped"))?,
                        endpoint
                            .functions
                            .get(&name)
                            .cloned()
                            .ok_or_else(|| mlua::Error::runtime("export unavailable"))?,
                        Arc::clone(&endpoint.alive),
                    )
                };
                if lua.globals().get::<String>("__resourceName")? == resource {
                    return function.call::<MultiValue>(values);
                }
                let transfer = Transfer {
                    origin: lua,
                    target: &target,
                    alive: Arc::clone(&alive),
                };
                let args = values
                    .into_iter()
                    .map(|v| transfer.value(v, 0))
                    .collect::<mlua::Result<MultiValue>>()?;
                let result = function.call::<MultiValue>(args)?;
                let transfer = Transfer {
                    origin: &target,
                    target: lua,
                    alive,
                };
                result
                    .into_iter()
                    .map(|v| transfer.value(v, 0))
                    .collect::<mlua::Result<MultiValue>>()
            },
        )?,
    )?;
    lua.globals().set("__resourceName", name)?;
    resource
        .vm
        .exec(include_bytes!("exports.lua"), "@romevi/exports.lua")
}

/// Values crossing from one resource's Lua state to another's: numbers, strings and booleans as
/// they are, tables copied, functions as functions that call back, and the API's objects as
/// the other resource's object for the same thing (`C:Transfer` in `api/class.lua`).
pub(crate) struct Transfer<'a> {
    pub origin: &'a Lua,
    pub target: &'a Lua,
    pub alive: Arc<AtomicBool>,
}
impl Transfer<'_> {
    pub fn values(&self, values: MultiValue) -> mlua::Result<MultiValue> {
        values.into_iter().map(|v| self.value(v, 0)).collect()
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

    fn value(&self, value: Value, depth: usize) -> mlua::Result<Value> {
        if depth > 16 {
            return Err(mlua::Error::runtime("export value nesting limit"));
        }
        match value {
            Value::Nil | Value::Boolean(_) | Value::Integer(_) | Value::Number(_) => Ok(value),
            // The `null` placeholder some values carry is `nil` on the other side.
            Value::LightUserData(pointer) if pointer.0.is_null() => Ok(Value::Nil),
            Value::String(value) => Ok(Value::String(self.target.create_string(value.as_bytes())?)),
            Value::Table(value)
                if value.metatable().is_some_and(|meta| {
                    matches!(meta.raw_get::<Value>("__class"), Ok(Value::String(_)))
                }) =>
            {
                self.object(value, depth)
            }
            Value::Table(value) => {
                let table = self.target.create_table()?;
                for pair in value.pairs::<Value, Value>() {
                    let (key, value) = pair?;
                    table.set(self.value(key, depth + 1)?, self.value(value, depth + 1)?)?;
                }
                Ok(Value::Table(table))
            }
            Value::Function(function) => {
                let origin = self.origin.weak();
                let alive = Arc::clone(&self.alive);
                Ok(Value::Function(self.target.create_function(
                    move |caller, args: MultiValue| {
                        if !alive.load(Ordering::Relaxed) {
                            return Err(mlua::Error::runtime("export resource stopped"));
                        }
                        let origin = origin.try_upgrade().ok_or_else(|| {
                            mlua::Error::runtime("export callback resource stopped")
                        })?;
                        let transfer = Transfer {
                            origin: caller,
                            target: &origin,
                            alive: Arc::clone(&alive),
                        };
                        let args = args
                            .into_iter()
                            .map(|v| transfer.value(v, 0))
                            .collect::<mlua::Result<MultiValue>>()?;
                        let result = function.call::<MultiValue>(args)?;
                        let transfer = Transfer {
                            origin: &origin,
                            target: caller,
                            alive: Arc::clone(&alive),
                        };
                        result
                            .into_iter()
                            .map(|v| transfer.value(v, 0))
                            .collect::<mlua::Result<MultiValue>>()
                    },
                )?))
            }
            _ => Err(mlua::Error::runtime("unsupported export value")),
        }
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
