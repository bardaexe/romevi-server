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
use crate::store::player_data::Store;
use romevi_script::{Runtime, mlua};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

/// The most keys one player has.
pub(in crate::resources) const MAX_KEYS: usize = 256;
/// The most changes kept for the hooks; one more drops the oldest.
const MAX_CHANGES: usize = 1024;

/// One entry: its value as JSON, and whether it is saved for the account.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    value: String,
    persisted: bool,
}

/// A player's entries, and the account they are saved for.
#[derive(Debug, Default)]
struct Holder {
    /// The portal account without `account:`; none for a player without one.
    account: Option<String>,
    entries: BTreeMap<String, Entry>,
}

/// One change, for `Player.OnDataChanged`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::resources) struct Changed {
    pub player: u64,
    pub key: String,
    /// The new value; none when it was cleared.
    pub value: Option<String>,
    pub old: Option<String>,
    pub persisted: bool,
    /// The resource that changed it.
    pub resource: String,
}

/// What one `SetData` asks: `value` none clears the key.
pub(in crate::resources) struct Setting<'a> {
    pub player: u64,
    pub key: &'a str,
    pub value: Option<String>,
    pub persist: bool,
    pub resource: &'a str,
}

/// Every player's data, and the changes not yet told.
#[derive(Debug, Default)]
pub(in crate::resources) struct Shelf {
    players: BTreeMap<u64, Holder>,
    changes: Vec<Changed>,
}

impl Shelf {
    /// Player `id` (of `account`, without `account:`) joined, with their persisted entries
    /// as `(key, JSON)`. No hook hears these.
    pub(in crate::resources) fn joined(
        &mut self,
        id: u64,
        account: Option<&str>,
        stored: Vec<(String, String)>,
    ) {
        let entries = stored
            .into_iter()
            .take(MAX_KEYS)
            .map(|(key, value)| {
                let entry = Entry {
                    value,
                    persisted: true,
                };
                (key, entry)
            })
            .collect();
        let holder = Holder {
            account: account.map(str::to_owned),
            entries,
        };
        self.players.insert(id, holder);
    }

    /// Player `id` left: what was not persisted is gone.
    pub(in crate::resources) fn left(&mut self, id: u64) {
        self.players.remove(&id);
        self.changes.retain(|change| change.player != id);
    }

    /// The value of `key` and whether it is persisted; none when there is no such entry.
    fn get(&self, id: u64, key: &str) -> Option<&Entry> {
        self.players.get(&id)?.entries.get(key)
    }

    /// Change one key, saving to or forgetting from `store` as the setting says: an error word
    /// (`gone`, `no-account`, `limit`, `storage`) when nothing changed.
    pub(in crate::resources) fn set(
        &mut self,
        setting: Setting<'_>,
        store: Option<&Store>,
        now: i64,
    ) -> Result<(), &'static str> {
        let holder = self.players.get_mut(&setting.player).ok_or("gone")?;
        let old = holder.entries.get(setting.key).cloned();
        let persist = setting.persist && setting.value.is_some();
        if setting.value.is_some() && old.is_none() && holder.entries.len() >= MAX_KEYS {
            return Err("limit");
        }
        if persist && holder.account.is_none() {
            return Err("no-account");
        }
        keep(
            holder.account.as_deref(),
            &setting,
            persist,
            old.as_ref(),
            store,
            now,
        )?;
        let entry = setting.value.clone().map(|value| Entry {
            value,
            persisted: persist,
        });
        match &entry {
            Some(entry) => holder.entries.insert(setting.key.to_owned(), entry.clone()),
            None => holder.entries.remove(setting.key),
        };
        if entry != old {
            self.told(Changed {
                player: setting.player,
                key: setting.key.to_owned(),
                value: setting.value,
                old: old.map(|old| old.value),
                persisted: persist,
                resource: setting.resource.to_owned(),
            });
        }
        Ok(())
    }

    /// Every key of player `id`, each cleared as [`Shelf::set`] clears one.
    pub(in crate::resources) fn clear(
        &mut self,
        id: u64,
        resource: &str,
        store: Option<&Store>,
        now: i64,
    ) -> Result<(), &'static str> {
        let keys: Vec<String> = self
            .players
            .get(&id)
            .ok_or("gone")?
            .entries
            .keys()
            .cloned()
            .collect();
        for key in keys {
            let setting = Setting {
                player: id,
                key: &key,
                value: None,
                persist: false,
                resource,
            };
            self.set(setting, store, now)?;
        }
        Ok(())
    }

    fn told(&mut self, change: Changed) {
        if self.changes.len() >= MAX_CHANGES {
            self.changes.remove(0);
        }
        self.changes.push(change);
    }
}

/// The store's side of one change: a persisted value saved, one no longer persisted (or
/// cleared) forgotten. `storage` when the database failed.
fn keep(
    account: Option<&str>,
    setting: &Setting<'_>,
    persist: bool,
    old: Option<&Entry>,
    store: Option<&Store>,
    now: i64,
) -> Result<(), &'static str> {
    let was_persisted = old.is_some_and(|old| old.persisted);
    if !persist && !was_persisted {
        return Ok(());
    }
    let (Some(account), Some(store)) = (account, store) else {
        return Err("storage");
    };
    let done = match (&setting.value, persist) {
        (Some(value), true) => store.save(account, setting.key, value, now),
        _ => store.remove(account, setting.key),
    };
    done.map_err(|error| {
        warn!("resource", "the players' data could not be saved: {error}");
        "storage"
    })
}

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

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;
