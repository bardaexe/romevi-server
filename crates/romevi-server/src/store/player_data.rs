// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' data that resources keep across joins (`player:SetData(key, value, { persist =
//! true })`): one row per portal account and key, its value as JSON, in the world file
//! (`db/world.sqlite`, table `player_data`). What is not persisted never comes here.
use rusqlite::{Connection, params};
use std::{path::Path, sync::Mutex, time::Duration};

/// How long a write waits for the database's lock before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// The persisted entries of the players' data.
pub(crate) struct Store {
    db: Mutex<Connection>,
}

impl Store {
    /// The table `player_data` in the database at `path` (made when it is not there).
    pub(crate) fn open(path: &Path) -> anyhow::Result<Self> {
        Self::with(Connection::open(path)?)
    }

    /// A database of its own in memory: a server that was given no world file (tests).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> anyhow::Result<Self> {
        db.busy_timeout(BUSY_TIMEOUT)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS player_data (
                 account TEXT NOT NULL,
                 key TEXT NOT NULL,
                 value TEXT NOT NULL,
                 updated INTEGER NOT NULL,
                 PRIMARY KEY (account, key)
             ) STRICT;",
        )?;
        Ok(Self { db: Mutex::new(db) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every persisted entry of `account` (without `account:`), as `(key, JSON)`, by key.
    pub(crate) fn load(&self, account: &str) -> rusqlite::Result<Vec<(String, String)>> {
        let db = self.db();
        let mut statement =
            db.prepare("SELECT key, value FROM player_data WHERE account = ?1 ORDER BY key")?;
        let rows = statement.query_map([account], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    /// Keeps `value` (JSON) under `key` for `account`, in place of what was there; `now` is the
    /// wall clock's Unix seconds.
    pub(crate) fn save(
        &self,
        account: &str,
        key: &str,
        value: &str,
        now: i64,
    ) -> rusqlite::Result<()> {
        self.db().execute(
            "INSERT INTO player_data (account, key, value, updated) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(account, key) DO UPDATE SET value = excluded.value, updated = excluded.updated",
            params![account, key, value, now],
        )?;
        Ok(())
    }

    /// Forgets `key` of `account`; nothing happens when it was not kept.
    pub(crate) fn remove(&self, account: &str, key: &str) -> rusqlite::Result<()> {
        self.db().execute(
            "DELETE FROM player_data WHERE account = ?1 AND key = ?2",
            params![account, key],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A moment for the tests' rows.
    const NOW: i64 = 1_800_000_000;

    #[test]
    fn entries_are_kept_per_account_and_replaced_by_key() {
        let store = Store::memory().unwrap();
        store.save("a1", "job", "\"police\"", NOW).unwrap();
        store.save("a1", "level", "3", NOW).unwrap();
        store.save("b2", "job", "\"medic\"", NOW).unwrap();
        store.save("a1", "level", "4", NOW + 1).unwrap();
        assert_eq!(
            store.load("a1").unwrap(),
            vec![
                ("job".to_owned(), "\"police\"".to_owned()),
                ("level".to_owned(), "4".to_owned())
            ]
        );
        store.remove("a1", "job").unwrap();
        store.remove("a1", "never-there").unwrap();
        assert_eq!(
            store.load("a1").unwrap(),
            vec![("level".to_owned(), "4".to_owned())]
        );
        assert_eq!(store.load("b2").unwrap().len(), 1);
        assert!(store.load("nobody").unwrap().is_empty());
    }

    #[test]
    fn a_file_keeps_its_entries_across_opens() {
        let path = std::env::temp_dir().join(format!(
            "romevi-player-data-test-{}-{}.sqlite",
            std::process::id(),
            NOW
        ));
        let remove = || {
            for suffix in ["", "-wal", "-shm"] {
                let mut name = path.clone().into_os_string();
                name.push(suffix);
                let _ = std::fs::remove_file(name);
            }
        };
        remove();
        Store::open(&path)
            .unwrap()
            .save("a1", "house", "{\"id\":7}", NOW)
            .unwrap();
        let again = Store::open(&path).unwrap().load("a1").unwrap();
        remove();
        assert_eq!(again, vec![("house".to_owned(), "{\"id\":7}".to_owned())]);
    }
}
