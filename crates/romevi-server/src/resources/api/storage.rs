// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Storage` (`romevi-script/src/api/storage.lua`): a resource's keys and
//! values in the server's SQLite file; and the installer of every server resource's database,
//! entity and bucket primitives.

use crate::store::{
    database::{Database, Options},
    scripts,
};
use romevi_script::{
    Runtime,
    figures::database_call,
    mlua::{self},
};
use rusqlite::Connection;
use std::{
    path::Path,
    sync::{Arc, Mutex, Weak},
};

/// Where a server's resources keep their values and rows.
#[derive(Clone)]
pub(in crate::resources) struct Opened {
    /// `Storage`'s, always in the server's own SQLite file.
    pub kept: Arc<Mutex<Connection>>,
    /// `Database`'s, wherever the owner wants it.
    pub database: Arc<Database>,
}

/// The file at `path` for `Storage`, and `Database` in it too.
#[cfg(test)]
pub(in crate::resources) fn open(path: &Path) -> anyhow::Result<Opened> {
    opened(path, None)
}

/// The file at `path` for `Storage`, and the resources' database the server opened, which is in
/// that file when it opened none.
pub(in crate::resources) fn opened(
    path: &Path,
    world: Option<&Weak<crate::app::Hub>>,
) -> anyhow::Result<Opened> {
    let kept = scripts::open(path)?;
    let hub = world.and_then(Weak::upgrade);
    let database = match hub.as_ref().and_then(|hub| hub.data.database.get()) {
        Some(database) => Arc::clone(database),
        None => Database::new(Options::sqlite(path))?,
    };
    Ok(Opened { kept, database })
}

/// Configures every resource the runtime starts: with a server, the entity classes' and the
/// routing buckets' primitives; always the storage, wardrobe and database primitives.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    opened: Opened,
    world: Option<Weak<crate::app::Hub>>,
) {
    runtime.configure(move |name, lua| {
        if let Some(world) = &world {
            super::entity::install(name, lua, world)?;
            super::bucket::primitives(name, lua, world)?;
            super::worldevent::primitives(name, lua, world)?;
            super::personalvehicle::primitives(name, lua, world)?;
        }
        primitives(name, lua, &opened.kept)?;
        super::wardrobe::primitives(lua)?;
        super::database::primitives(lua, &opened.database)
    });
}

/// The file, locked for one piece of work.
fn locked(db: &Mutex<Connection>) -> mlua::Result<std::sync::MutexGuard<'_, Connection>> {
    db.lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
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
