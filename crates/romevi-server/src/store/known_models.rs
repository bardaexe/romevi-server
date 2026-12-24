// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models of the game's own population the players' games have, and whose: one row per model
//! and portal account, in the world file (`db/world.sqlite`, table `known_models`), so a server
//! knows them again when it starts.
use super::world_file::{Kept, WorldFile};
use rusqlite::{Connection, params};
use std::sync::Arc;

/// The kept models.
pub(crate) struct Store {
    db: Kept,
}

/// Makes the table when it is not there.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS known_models (
             model INTEGER NOT NULL,
             account TEXT NOT NULL,
             PRIMARY KEY (model, account)
         ) STRICT;",
    )
}

impl Store {
    /// The table `known_models` in the world file (made when it is not there).
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &[])?,
        })
    }

    /// A database of its own in memory (tests).
    #[cfg(test)]
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// Every model kept, with each account that has it: read from the file, once, at the start.
    pub(crate) fn load(&self) -> rusqlite::Result<Vec<(u64, String)>> {
        self.db.recorded(|db| {
            let mut statement = db.prepare("SELECT model, account FROM known_models")?;
            // A model is a 64-bit key; the database keeps the same bits as a signed number.
            let rows =
                statement.query_map([], |row| Ok((row.get::<_, i64>(0)? as u64, row.get(1)?)))?;
            rows.collect()
        })
    }

    /// Keeps `models`, each with the account that has it.
    pub(crate) fn keep(&self, models: &[(u64, String)]) -> rusqlite::Result<()> {
        let models = models.to_owned();
        self.db.record(move |db| {
            let all = db.savepoint()?;
            for (model, account) in &models {
                all.execute(
                    "INSERT OR IGNORE INTO known_models (model, account) VALUES (?1, ?2)",
                    params![*model as i64, account],
                )?;
            }
            all.commit()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_kept_once_an_account_with_all_their_bits() {
        let store = Store::memory().unwrap();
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
