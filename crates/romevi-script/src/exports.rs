use crate::runtime::Resource;
use mlua::{Function, Lua, MultiValue, Value, WeakLua};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

struct Endpoint {
    lua: WeakLua,
    functions: BTreeMap<String, Function>,
    alive: Arc<AtomicBool>,
}
#[derive(Clone, Default)]
pub(crate) struct ExportRegistry(Arc<Mutex<BTreeMap<String, Endpoint>>>);
impl ExportRegistry {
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

struct Transfer<'a> {
    origin: &'a Lua,
    target: &'a Lua,
    alive: Arc<AtomicBool>,
}
impl Transfer<'_> {
    fn value(&self, value: Value, depth: usize) -> mlua::Result<Value> {
        if depth > 16 {
            return Err(mlua::Error::runtime("export value nesting limit"));
        }
        match value {
            Value::Nil | Value::Boolean(_) | Value::Integer(_) | Value::Number(_) => Ok(value),
            // The `null` placeholder some values carry is `nil` on the other side.
            Value::LightUserData(pointer) if pointer.0.is_null() => Ok(Value::Nil),
            Value::String(value) => Ok(Value::String(self.target.create_string(value.as_bytes())?)),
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
