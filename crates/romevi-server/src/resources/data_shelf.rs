// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shelf of shared data: values resources keep by key, that every resource reads.
use crate::store::player_data::Store;
use std::collections::BTreeMap;

/// The most keys one player has.
pub(in crate::resources) const MAX_KEYS: usize = 256;
/// The most changes kept for the hooks; one more drops the oldest.
const MAX_CHANGES: usize = 1024;

/// One entry: its value as JSON, and whether it is saved for the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::resources) struct Entry {
    pub value: String,
    pub persisted: bool,
}

/// A player's entries, and the account they are saved for.
#[derive(Debug, Default)]
pub(in crate::resources) struct Holder {
    /// The portal account without `account:`; none for a player without one.
    account: Option<String>,
    pub entries: BTreeMap<String, Entry>,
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
    pub players: BTreeMap<u64, Holder>,
    pub changes: Vec<Changed>,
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
    pub(in crate::resources) fn get(&self, id: u64, key: &str) -> Option<&Entry> {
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

#[cfg(test)]
#[path = "data_shelf_tests.rs"]
mod tests;
