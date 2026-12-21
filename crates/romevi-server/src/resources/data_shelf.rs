// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shelf of shared data: values resources keep by key on a holder (a player, an entity),
//! that every resource reads. Values are JSON text, as the Lua side encodes them. It stays on the
//! server; no game sees it.
//!
//! The players' shelf (`api::player::data`) is keyed by player id and saves persisted entries
//! for the player's portal account through a [`Saving`]; the entities' (`api::entity::data`) by
//! entity id, and never persists.
use std::collections::BTreeMap;

/// The most keys one holder has.
pub(in crate::resources) const MAX_KEYS: usize = 256;
/// The most changes kept for the hooks; one more drops the oldest.
const MAX_CHANGES: usize = 1024;

/// One entry: its value as JSON, and whether it is saved for the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::resources) struct Entry {
    pub value: String,
    pub persisted: bool,
}

/// A holder's entries, and the account they are saved for.
#[derive(Debug, Default)]
struct Holder {
    /// The portal account without `account:`; none for a player without one and for an entity.
    account: Option<String>,
    entries: BTreeMap<String, Entry>,
}

/// One change, for the hooks (`Player.OnDataChanged`, `Entity.OnDataChanged`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::resources) struct Changed<Id> {
    pub holder: Id,
    pub key: String,
    /// The new value; none when it was cleared.
    pub value: Option<String>,
    pub old: Option<String>,
    pub persisted: bool,
    /// The resource that changed it.
    pub resource: String,
}

/// What one `SetData` asks: `value` none clears the key.
pub(in crate::resources) struct Setting<'a, Id> {
    pub holder: Id,
    pub key: &'a str,
    pub value: Option<String>,
    pub persist: bool,
    pub resource: &'a str,
}

/// Where persisted entries are saved: the players' store. A shelf without one persists nothing.
pub(in crate::resources) trait Saving {
    /// Saves `value` of `key` for `account`, or forgets the key (`value` none); the error in
    /// words when it failed.
    fn save(&self, account: &str, key: &str, value: Option<&str>) -> Result<(), String>;
}

/// Every holder's data, and the changes not yet told.
#[derive(Debug)]
pub(in crate::resources) struct Shelf<Id> {
    holders: BTreeMap<Id, Holder>,
    changes: Vec<Changed<Id>>,
}

impl<Id> Default for Shelf<Id> {
    fn default() -> Self {
        Self {
            holders: BTreeMap::new(),
            changes: Vec::new(),
        }
    }
}

impl<Id: Ord + Copy> Shelf<Id> {
    /// Holder `id` (of `account`, without `account:`) came, with its persisted entries as
    /// `(key, JSON)`. No hook hears these.
    pub(in crate::resources) fn joined(
        &mut self,
        id: Id,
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
        self.holders.insert(id, holder);
    }

    /// Holder `id`, with no entries and no account, unless it is there already.
    pub(in crate::resources) fn open(&mut self, id: Id) {
        self.holders.entry(id).or_default();
    }

    /// Whether holder `id` is there.
    pub(in crate::resources) fn holds(&self, id: Id) -> bool {
        self.holders.contains_key(&id)
    }

    /// Holder `id` left: what was not persisted is gone, and its changes not yet told too.
    pub(in crate::resources) fn left(&mut self, id: Id) {
        self.holders.remove(&id);
        self.changes.retain(|change| change.holder != id);
    }

    /// The value of `key` and whether it is persisted; none when there is no such entry.
    pub(in crate::resources) fn get(&self, id: Id, key: &str) -> Option<&Entry> {
        self.holders.get(&id)?.entries.get(key)
    }

    /// Every entry of holder `id`; none when it is not there.
    pub(in crate::resources) fn entries(&self, id: Id) -> Option<&BTreeMap<String, Entry>> {
        self.holders.get(&id).map(|holder| &holder.entries)
    }

    /// The changes not yet told, oldest first.
    pub(in crate::resources) fn take_changes(&mut self) -> Vec<Changed<Id>> {
        std::mem::take(&mut self.changes)
    }

    /// Change one key, saving it with `saving` or forgetting it there as the setting says: an
    /// error word (`gone`, `no-account`, `limit`, `storage`) when nothing changed.
    pub(in crate::resources) fn set(
        &mut self,
        setting: Setting<'_, Id>,
        saving: Option<&dyn Saving>,
    ) -> Result<(), &'static str> {
        let holder = self.holders.get_mut(&setting.holder).ok_or("gone")?;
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
            saving,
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
                holder: setting.holder,
                key: setting.key.to_owned(),
                value: setting.value,
                old: old.map(|old| old.value),
                persisted: persist,
                resource: setting.resource.to_owned(),
            });
        }
        Ok(())
    }

    /// Every key of holder `id`, each cleared as [`Shelf::set`] clears one.
    pub(in crate::resources) fn clear(
        &mut self,
        id: Id,
        resource: &str,
        saving: Option<&dyn Saving>,
    ) -> Result<(), &'static str> {
        let keys: Vec<String> = self
            .holders
            .get(&id)
            .ok_or("gone")?
            .entries
            .keys()
            .cloned()
            .collect();
        for key in keys {
            let setting = Setting {
                holder: id,
                key: &key,
                value: None,
                persist: false,
                resource,
            };
            self.set(setting, saving)?;
        }
        Ok(())
    }

    fn told(&mut self, change: Changed<Id>) {
        if self.changes.len() >= MAX_CHANGES {
            self.changes.remove(0);
        }
        self.changes.push(change);
    }
}

/// The saving side of one change: a persisted value saved, one no longer persisted (or cleared)
/// forgotten. `storage` when there is nowhere to save, or saving failed.
fn keep<Id>(
    account: Option<&str>,
    setting: &Setting<'_, Id>,
    persist: bool,
    old: Option<&Entry>,
    saving: Option<&dyn Saving>,
) -> Result<(), &'static str> {
    let was_persisted = old.is_some_and(|old| old.persisted);
    if !persist && !was_persisted {
        return Ok(());
    }
    let (Some(account), Some(saving)) = (account, saving) else {
        return Err("storage");
    };
    let value = setting.value.as_deref().filter(|_| persist);
    saving.save(account, setting.key, value).map_err(|error| {
        warn!("resource", "the shared data could not be saved: {error}");
        "storage"
    })
}

/// A value as a hook hands it over: the JSON decoded, or null for none.
pub(in crate::resources) fn decoded(text: Option<&str>) -> serde_json::Value {
    text.and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(serde_json::Value::Null)
}

#[cfg(test)]
#[path = "data_shelf_tests.rs"]
mod tests;
