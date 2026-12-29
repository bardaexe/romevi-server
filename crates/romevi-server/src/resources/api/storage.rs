// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Storage` (`romevi-script/src/api/storage.lua`): a resource's keys and
//! values in the resources' database; and the installer of every server resource's database,
//! entity and bucket primitives.

use romevi_script::{
    Runtime,
    figures::database_call,
    mlua::{self},
};
use rusqlite::Connection;

pub(in crate::resources) use crate::store::scripts::open;
#[cfg(test)]
use crate::store::scripts::query;
use std::sync::{Arc, Mutex};

/// Configures every resource the runtime starts: with a server, the entity classes' and the
/// routing buckets' primitives; always the storage, wardrobe and database primitives.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    db: Arc<Mutex<Connection>>,
    world: Option<std::sync::Weak<crate::app::Hub>>,
) {
    runtime.configure(move |name, lua| {
        if let Some(world) = &world {
            super::entity::install(name, lua, world)?;
            super::bucket::primitives(name, lua, world)?;
            super::worldevent::primitives(name, lua, world)?;
            super::personalvehicle::primitives(name, lua, world)?;
        }
        primitives(name, lua, &db)?;
        super::wardrobe::primitives(lua)?;
        super::database::primitives(lua, &db)
    });
}

/// The database, locked for one piece of work. A deadline left by earlier work is cleared:
/// only work that sets its own ([`deadline`]) is timed.
pub(super) fn locked(
    db: &Mutex<Connection>,
) -> mlua::Result<std::sync::MutexGuard<'_, Connection>> {
    let guard = db
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
    guard
        .progress_handler(0, None::<fn() -> bool>)
        .map_err(mlua::Error::external)?;
    Ok(guard)
}

/// The primitives of the `Storage` group (`romevi-script/src/api/storage.lua`). The group checks
/// its arguments.
fn primitives(owner: &str, lua: &mlua::Lua, db: &Arc<Mutex<Connection>>) -> mlua::Result<()> {
    let primitives = romevi_script::primitives(lua)?;
    let (kept, resource) = (Arc::clone(db), owner.to_owned());
    primitives.set(
        "storageGet",
        lua.create_function(move |lua, key: String| {
            use rusqlite::OptionalExtension;
            let _counted = database_call(lua);
            locked(&kept)?
                .query_row(
                    "SELECT value FROM resource_kvp WHERE resource=?1 AND key=?2",
                    [&resource, &key],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(mlua::Error::external)
        })?,
    )?;
    let (kept, resource) = (Arc::clone(db), owner.to_owned());
    primitives.set(
        "storageSet",
        lua.create_function(move |lua, (key, value): (String, Option<String>)| {
            let _counted = database_call(lua);
            let db = locked(&kept)?;
            match value {
                Some(value) => db.execute(
                    "INSERT INTO resource_kvp VALUES (?1,?2,?3) ON CONFLICT(resource,key) DO UPDATE SET value=excluded.value",
                    [&resource, &key, &value],
                ),
                None => db.execute(
                    "DELETE FROM resource_kvp WHERE resource=?1 AND key=?2",
                    [&resource, &key],
                ),
            }
            .map_err(mlua::Error::external)?;
            Ok(())
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
