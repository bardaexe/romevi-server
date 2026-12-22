// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models of the game's own population the players' games have, and whose: one row per model
//! and portal account, in the world file (`db/world.sqlite`, table `known_models`), so a server
//! knows them again when it starts.
use rusqlite::{Connection, params};
use std::{path::Path, sync::Mutex, time::Duration};

/// How long a write waits for the database's lock before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// The kept models.
pub(crate) struct Store {
    db: Mutex<Connection>,
}

impl Store {
    /// The table `known_models` in the database at `path` (made when it is not there).
    pub(crate) fn open(path: &Path) -> anyhow::Result<Self> {
        Self::with(Connection::open(path)?)
    }

    fn with(db: Connection) -> anyhow::Result<Self> {
        db.busy_timeout(BUSY_TIMEOUT)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS known_models (
                 model INTEGER NOT NULL,
                 account TEXT NOT NULL,
                 PRIMARY KEY (model, account)
             ) STRICT;",
        )?;
        Ok(Self { db: Mutex::new(db) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every model kept, with each account that has it.
    pub(crate) fn load(&self) -> rusqlite::Result<Vec<(u64, String)>> {
        let db = self.db();
        let mut statement = db.prepare("SELECT model, account FROM known_models")?;
        // A model is a 64-bit key; the database keeps the same bits as a signed number.
        let rows =
            statement.query_map([], |row| Ok((row.get::<_, i64>(0)? as u64, row.get(1)?)))?;
        rows.collect()
    }

    /// Keeps `models`, each with the account that has it.
    pub(crate) fn keep(&self, models: &[(u64, String)]) -> rusqlite::Result<()> {
        let mut db = self.db();
        let all = db.transaction()?;
        for (model, account) in models {
            all.execute(
                "INSERT OR IGNORE INTO known_models (model, account) VALUES (?1, ?2)",
                params![*model as i64, account],
            )?;
        }
        all.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_kept_once_an_account_with_all_their_bits() {
        let store = Store::with(Connection::open_in_memory().unwrap()).unwrap();
        let models = vec![(u64::MAX, "one".to_owned()), (7, "one".to_owned())];
        store.keep(&models).unwrap();
        store
            .keep(&[(7, "two".to_owned()), (7, "one".to_owned())])
            .unwrap();
        let mut kept = store.load().unwrap();
        kept.sort();
        let expected = [(7, "one"), (7, "two"), (u64::MAX, "one")];
        assert_eq!(
            kept,
            expected.map(|(model, account)| (model, account.to_owned()))
        );
    }
}
