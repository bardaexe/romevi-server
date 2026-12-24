// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' ammunition between their visits: one row per portal account and ammunition type,
//! in the world file (`db/world.sqlite`, table `ammunition`).
use super::world_file::{Kept, WorldFile};
use rusqlite::{Connection, params};
use std::sync::Arc;

/// The kept ammunition.
pub(crate) struct Store {
    db: Kept,
}

/// Makes the table when it is not there.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS ammunition (
             account TEXT NOT NULL,
             ammo INTEGER NOT NULL,
             rounds INTEGER NOT NULL,
             PRIMARY KEY (account, ammo)
         ) STRICT;",
    )
}

impl Store {
    /// The table `ammunition` in the world file (made when it is not there).
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &["ammunition"])?,
        })
    }

    /// A database of its own in memory (tests).
    #[cfg(test)]
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// The rounds kept for `account`, by type.
    pub(crate) fn load(&self, account: &str) -> rusqlite::Result<Vec<(u32, u32)>> {
        let db = self.db.now();
        let mut statement =
            db.prepare("SELECT ammo, rounds FROM ammunition WHERE account = ?1 ORDER BY ammo")?;
        let rows = statement.query_map([account], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    /// Keeps `rounds` for `account`, in place of all that was there.
    pub(crate) fn keep(&self, account: &str, rounds: &[(u32, u32)]) -> rusqlite::Result<()> {
        let (account, rounds) = (account.to_owned(), rounds.to_owned());
        self.db.change(move |db| {
            let all = db.savepoint()?;
            all.execute("DELETE FROM ammunition WHERE account = ?1", [&account])?;
            for (ammo, rounds) in &rounds {
                all.execute(
                    "INSERT INTO ammunition (account, ammo, rounds) VALUES (?1, ?2, ?3)",
                    params![account, ammo, rounds],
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
    fn an_account_s_rounds_are_kept_whole_and_apart() {
        let store = Store::memory().unwrap();
        store.keep("one", &[(u32::MAX, 30), (7, 5)]).unwrap();
        store.keep("two", &[(7, 1)]).unwrap();
        assert_eq!(store.load("one").unwrap(), [(7, 5), (u32::MAX, 30)]);
        store.keep("one", &[(7, 4)]).unwrap();
        assert_eq!(store.load("one").unwrap(), [(7, 4)]);
        assert_eq!(store.load("two").unwrap(), [(7, 1)]);
        assert!(store.load("three").unwrap().is_empty());
    }
}
