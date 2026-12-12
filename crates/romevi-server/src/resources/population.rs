//! Server-only population bridge. There is deliberately no network event.
use crate::Shared;
use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};
use romevi_session::shared_world::entities::Spawn;
use std::sync::Weak;

pub(super) fn install(lua: &Lua, owner: &str, server: Option<Weak<Shared>>) -> mlua::Result<()> {
    let owner = owner.to_owned();
    lua.globals().set(
        "SetWorldPopulation",
        lua.create_function(move |lua, entries: Table| {
            let shared = server
                .as_ref()
                .and_then(Weak::upgrade)
                .ok_or_else(|| mlua::Error::runtime("the world is unavailable"))?;
            let world = shared
                .world
                .get()
                .ok_or_else(|| mlua::Error::runtime("population needs the server's world"))?;
            if entries.raw_len() > 512 {
                return Err(mlua::Error::runtime("population exceeds 512 entities"));
            }
            let mut spawns = Vec::new();
            for entry in entries.sequence_values::<Table>() {
                let mut entry = lua.from_value::<serde_json::Value>(Value::Table(entry?))?;
                // Catalog hashes are decimal strings in Lua: u64 models must never
                // pass through floating-point JSON numbers or signed Lua integers.
                for field in ["model", "driver_model"] {
                    if let Some(serde_json::Value::String(text)) = entry.get(field) {
                        let model = text.parse::<u64>().map_err(mlua::Error::external)?;
                        entry[field] = serde_json::Value::from(model);
                    }
                }
                spawns.push(serde_json::from_value::<Spawn>(entry).map_err(mlua::Error::external)?);
                if spawns.len() > 512 {
                    return Err(mlua::Error::runtime("population exceeds 512 entities"));
                }
            }
            world
                .resource_population(&owner, &spawns)
                .map_err(mlua::Error::external)?;
            Ok(spawns.len())
        })?,
    )
}
