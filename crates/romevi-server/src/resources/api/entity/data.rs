// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entities' shared data (`entity:SetData`, `GetData`, `GetAllData`, `ClearData`,
//! `Entity.OnDataChanged`): values resources keep on a vehicle, ped, object or pickup, by key,
//! that every resource reads. It stays on the server; no game sees it, and nothing of it is
//! saved (an entity does not outlive a restart).
//!
//! The host owns the shelf, as it owns the players' book. An entity's holder is opened by the
//! first value set while it is in the world, and dropped once its removal was handed to every
//! resource ([`told`]), so `Entity.OnRemoved` still reads it; no hook hears that drop. Data a
//! resource set stays when that resource stops.

use super::{Answer, GONE, kind_word, read};
use crate::app::Hub;
use crate::resources::data_shelf::{Changed, Setting, Shelf, decoded};
use romevi_script::{Runtime, mlua};
use romevi_session::resource::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// The hook every resource hears a change by.
const HOOK: &str = "Entity.OnDataChanged";

/// The entities' data, and what each holder is.
#[derive(Debug, Default)]
pub(in crate::resources) struct Book {
    shelf: Shelf<u64>,
    /// Each holder's kind word and model, as it was when its holder was opened: the hook's
    /// reference to it.
    what: BTreeMap<u64, (&'static str, i64)>,
}

pub(in crate::resources) type Shared = Arc<Mutex<Book>>;

fn book(shared: &Shared) -> MutexGuard<'_, Book> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Adds the data primitives to `P.entities` of every server resource; nothing without a server.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    shared: Shared,
    world: Option<Weak<Hub>>,
) {
    runtime.also_configure(move |name, lua| {
        let Some(world) = &world else {
            return Ok(());
        };
        let Ok(primitives) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        let Some(table) = primitives.get::<Option<mlua::Table>>("entities")? else {
            return Ok(());
        };
        writing(name, lua, &table, &shared, world)?;
        reading(lua, &table, &shared)
    });
}

/// Entity `id` while it is in the world as one of the API's entities (not a door): its id, kind
/// word and model.
fn alive(world: &Weak<Hub>, id: i64) -> Option<(u64, &'static str, i64)> {
    let (kind, model) = read(world, id, &[], |entity| {
        (kind_word(entity), entity.model as i64)
    })?;
    let id = u64::try_from(id).ok()?;
    (kind != "door").then_some((id, kind, model))
}

/// `true`, or `false` and the reason.
fn said(done: Result<(), &'static str>) -> Answer {
    match done {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why)),
    }
}

/// `setData(id, key, json)` (`json` nil clears the key) and `clearData(id)`: `true`, or
/// `false` and `gone` (the entity is not in the world) or `limit`.
fn writing(
    name: &str,
    lua: &mlua::Lua,
    table: &mlua::Table,
    shared: &Shared,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let (data, hub, resource) = (Arc::clone(shared), world.clone(), name.to_owned());
    table.set(
        "setData",
        lua.create_function(move |_, (id, key, value): (i64, String, Option<String>)| {
            let Some((holder, kind, model)) = alive(&hub, id) else {
                return Ok(GONE);
            };
            let mut book = book(&data);
            if !book.shelf.holds(holder) {
                if value.is_none() {
                    return Ok((true, None));
                }
                book.shelf.open(holder);
                book.what.insert(holder, (kind, model));
            }
            let setting = Setting {
                holder,
                key: &key,
                value,
                persist: false,
                resource: &resource,
            };
            Ok(said(book.shelf.set(setting, None)))
        })?,
    )?;
    let (data, hub, resource) = (Arc::clone(shared), world.clone(), name.to_owned());
    table.set(
        "clearData",
        lua.create_function(move |_, id: i64| {
            let Some((holder, _, _)) = alive(&hub, id) else {
                return Ok(GONE);
            };
            let mut book = book(&data);
            if !book.shelf.holds(holder) {
                return Ok((true, None));
            }
            Ok(said(book.shelf.clear(holder, &resource, None)))
        })?,
    )
}

/// `data(id, key)`: the JSON, or nil; `allData(id)`: keys to JSON, nil for an entity without
/// data. Both read while `Entity.OnRemoved` runs, and find nothing after.
fn reading(lua: &mlua::Lua, table: &mlua::Table, shared: &Shared) -> mlua::Result<()> {
    let data = Arc::clone(shared);
    table.set(
        "data",
        lua.create_function(move |_, (id, key): (i64, String)| {
            let Ok(holder) = u64::try_from(id) else {
                return Ok(None);
            };
            let book = book(&data);
            Ok(book
                .shelf
                .get(holder, &key)
                .map(|entry| entry.value.clone()))
        })?,
    )?;
    let data = Arc::clone(shared);
    table.set(
        "allData",
        lua.create_function(move |lua, id: i64| {
            let Ok(holder) = u64::try_from(id) else {
                return Ok(None);
            };
            let book = book(&data);
            let Some(entries) = book.shelf.entries(holder) else {
                return Ok(None);
            };
            let table = lua.create_table()?;
            for (key, entry) in entries {
                table.set(key.as_str(), entry.value.as_str())?;
            }
            Ok(Some(table))
        })?,
    )
}

/// The server told the resources `event`, and every resource was handed it: after an entity's
/// removal, its data goes, with its changes not yet told.
pub(in crate::resources) fn told(shared: &Shared, event: &Event) {
    if event.name != crate::world::vehicles::REMOVED {
        return;
    }
    let Some(id) = event
        .args
        .first()
        .and_then(|body| body.get("entity"))
        .and_then(Value::as_u64)
    else {
        return;
    };
    let mut book = book(shared);
    book.shelf.left(id);
    book.what.remove(&id);
}

/// The changes not yet told, oldest first, each with its entity's reference
/// `{ id, kind, model }` for the hook.
pub(in crate::resources) fn changes(shared: &Shared) -> Vec<(Changed<u64>, Value)> {
    let mut book = book(shared);
    let changes = book.shelf.take_changes();
    changes
        .into_iter()
        .map(|change| {
            let reference = match book.what.get(&change.holder) {
                Some((kind, model)) => json!({"id": change.holder, "kind": kind, "model": model}),
                None => json!({"id": change.holder}),
            };
            (change, reference)
        })
        .collect()
}

/// `Entity.OnDataChanged` for one change.
pub(in crate::resources) fn changed(
    runtime: &mut Runtime,
    (change, reference): &(Changed<u64>, Value),
) {
    if !runtime.listens_to(HOOK) {
        return;
    }
    let table = json!({
        "key": change.key,
        "value": decoded(change.value.as_deref()),
        "old": decoded(change.old.as_deref()),
        "resource": change.resource,
    });
    runtime.fire(HOOK, &[reference.clone(), table]);
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;
