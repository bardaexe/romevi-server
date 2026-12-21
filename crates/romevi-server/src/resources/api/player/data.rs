// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' shared data (`player:SetData`, `GetData`, `GetAllData`, `ClearData`,
//! `IsDataPersisted`, `Player.OnDataChanged`): values resources keep on a player, by key, that
//! every resource reads. It stays on the server; no game sees it.
//!
//! Each entry says whether it is persisted, and the latest `SetData` of a key decides: a
//! persisted entry is saved for the player's portal account in the world file
//! (`crate::store::player_data`) and comes back when they join again, one set without `persist`
//! is forgotten there. Values are JSON text, as the Lua side encodes them.
use super::{Players, book};
use crate::resources::data_shelf::{Changed, Setting};
use romevi_script::{Runtime, mlua};
use serde_json::{Value, json};
use std::sync::{Arc, Weak};

/// Player `id` (of `account`) joined: their persisted entries are read from the server's
/// store before any resource hears them join.
pub(in crate::resources) fn joined(
    players: &Players,
    world: Option<&Weak<crate::app::Hub>>,
    id: u64,
    account: Option<&str>,
) {
    let stored = match (account, world.and_then(Weak::upgrade)) {
        (Some(account), Some(hub)) => hub.player_data().load(account).unwrap_or_else(|error| {
            warn!(
                "resource",
                "player {id}'s saved data could not be read: {error}"
            );
            Vec::new()
        }),
        _ => Vec::new(),
    };
    book(players).data.joined(id, account, stored);
}

/// The changes not yet told, oldest first.
pub(in crate::resources) fn changes(players: &Players) -> Vec<Changed> {
    std::mem::take(&mut book(players).data.changes)
}

/// `Player.OnDataChanged` for one change.
pub(in crate::resources) fn changed(runtime: &mut Runtime, change: &Changed) {
    let parse = |text: &Option<String>| {
        text.as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .unwrap_or(Value::Null)
    };
    let table = json!({
        "key": change.key,
        "value": parse(&change.value),
        "old": parse(&change.old),
        "persisted": change.persisted,
        "resource": change.resource,
    });
    super::hook(
        runtime,
        "Player.OnDataChanged",
        &[json!(change.player), table],
    );
}

/// The data primitives of `Player`: `P.setPlayerData(id, key, json, persist)` (`json` nil
/// clears the key) and `P.clearPlayerData(id)` give `true`, or `false` and a reason;
/// `P.playerData(id, key)` the JSON and whether it is persisted; `P.allPlayerData(id)` a table
/// of keys to JSON, nil once the player left.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let (shelf, hub, resource) = (Arc::clone(players), world.cloned(), name.to_owned());
    primitives.set(
        "setPlayerData",
        lua.create_function(
            move |_, (id, key, value, persist): (i64, String, Option<String>, bool)| {
                let setting = Setting {
                    player: super::player_id(id),
                    key: &key,
                    value,
                    persist,
                    resource: &resource,
                };
                let hub = hub.as_ref().and_then(Weak::upgrade);
                let store = hub.as_deref().map(crate::app::Hub::player_data);
                let done = book(&shelf).data.set(setting, store, wall_clock());
                Ok(answer(done))
            },
        )?,
    )?;
    let (shelf, hub, resource) = (Arc::clone(players), world.cloned(), name.to_owned());
    primitives.set(
        "clearPlayerData",
        lua.create_function(move |_, id: i64| {
            let hub = hub.as_ref().and_then(Weak::upgrade);
            let store = hub.as_deref().map(crate::app::Hub::player_data);
            let done =
                book(&shelf)
                    .data
                    .clear(super::player_id(id), &resource, store, wall_clock());
            Ok(answer(done))
        })?,
    )?;
    reading(lua, primitives, players)
}

/// `P.playerData` and `P.allPlayerData`.
fn reading(lua: &mlua::Lua, primitives: &mlua::Table, players: &Players) -> mlua::Result<()> {
    let shelf = Arc::clone(players);
    primitives.set(
        "playerData",
        lua.create_function(move |_, (id, key): (i64, String)| {
            let book = book(&shelf);
            let entry = book.data.get(super::player_id(id), &key);
            Ok((
                entry.map(|entry| entry.value.clone()),
                entry.is_some_and(|entry| entry.persisted),
            ))
        })?,
    )?;
    let shelf = Arc::clone(players);
    primitives.set(
        "allPlayerData",
        lua.create_function(move |lua, id: i64| {
            let book = book(&shelf);
            let Some(holder) = book.data.players.get(&super::player_id(id)) else {
                return Ok(None);
            };
            let table = lua.create_table()?;
            for (key, entry) in &holder.entries {
                table.set(key.as_str(), entry.value.as_str())?;
            }
            Ok(Some(table))
        })?,
    )
}

/// `true`, or `false` and the reason.
fn answer(done: Result<(), &'static str>) -> (bool, Option<&'static str>) {
    match done {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why)),
    }
}

/// The wall clock's Unix seconds, as the store keeps them.
fn wall_clock() -> i64 {
    i64::try_from(crate::app::hub::wall_clock()).unwrap_or(i64::MAX)
}
