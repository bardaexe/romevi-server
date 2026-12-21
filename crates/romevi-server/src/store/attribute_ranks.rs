// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character attribute ranks resources set for players (`player:SetAttributeRank`): one row
//! per portal account and attribute, in the world file (`db/world.sqlite`, table
//! `attribute_ranks`). Each server has its own file, so a player has the ranks of each server
//! there only. An account with no row has the game's own ranks.
use rusqlite::{Connection, params};
use std::{path::Path, sync::Mutex, time::Duration};

/// How long a write waits for the database's lock before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// The kept attribute ranks.
pub(crate) struct Store {
    db: Mutex<Connection>,
}

impl Store {
    /// The table `attribute_ranks` in the database at `path` (made when it is not there).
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
             CREATE TABLE IF NOT EXISTS attribute_ranks (
                 account TEXT NOT NULL,
                 attribute INTEGER NOT NULL,
                 rank INTEGER NOT NULL,
                 updated INTEGER NOT NULL,
                 PRIMARY KEY (account, attribute)
             ) STRICT;",
        )?;
        Ok(Self { db: Mutex::new(db) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every rank kept for `account` (without `account:`), as `(attribute, rank)`, by attribute.
    /// A row whose numbers are no attribute or rank (a file edited by hand) is left out.
    pub(crate) fn load(&self, account: &str) -> rusqlite::Result<Vec<(u8, u8)>> {
        let db = self.db();
        let mut statement = db.prepare(
            "SELECT attribute, rank FROM attribute_ranks WHERE account = ?1 ORDER BY attribute",
        )?;
        let rows = statement.query_map([account], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut ranks = Vec::new();
        for row in rows {
            let (attribute, rank) = row?;
            if let (Ok(attribute), Ok(rank)) = (u8::try_from(attribute), u8::try_from(rank)) {
                ranks.push((attribute, rank));
            }
        }
        Ok(ranks)
    }

    /// Keeps `rank` for `attribute` of `account`, in place of what was there; `now` is the wall
    /// clock's Unix seconds.
    pub(crate) fn save(
        &self,
        account: &str,
        attribute: u8,
        rank: u8,
        now: i64,
    ) -> rusqlite::Result<()> {
        self.db().execute(
            "INSERT INTO attribute_ranks (account, attribute, rank, updated) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT(account, attribute) \
             DO UPDATE SET rank = excluded.rank, updated = excluded.updated",
            params![account, attribute, rank, now],
        )?;
        Ok(())
    }

    /// Forgets `attribute` of `account`; nothing happens when it was not kept.
    pub(crate) fn remove(&self, account: &str, attribute: u8) -> rusqlite::Result<()> {
        self.db().execute(
            "DELETE FROM attribute_ranks WHERE account = ?1 AND attribute = ?2",
            params![account, attribute],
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
    fn ranks_are_kept_per_account_and_replaced_by_attribute() {
        let store = Store::memory().unwrap();
        store.save("a1", 31, 80, NOW).unwrap();
        store.save("a1", 30, 10, NOW).unwrap();
        store.save("b2", 31, 5, NOW).unwrap();
        store.save("a1", 31, 90, NOW + 1).unwrap();
        assert_eq!(store.load("a1").unwrap(), vec![(30, 10), (31, 90)]);
        store.remove("a1", 30).unwrap();
        store.remove("a1", 7).unwrap();
        assert_eq!(store.load("a1").unwrap(), vec![(31, 90)]);
        assert_eq!(store.load("b2").unwrap(), vec![(31, 5)]);
        assert!(store.load("nobody").unwrap().is_empty());
    }

    #[test]
    fn rows_that_are_no_rank_are_left_out() {
        let store = Store::memory().unwrap();
        store
            .db()
            .execute(
                "INSERT INTO attribute_ranks VALUES ('a1', 300, 5, 0), ('a1', 2, -1, 0)",
                [],
            )
            .unwrap();
        store.save("a1", 3, 4, NOW).unwrap();
        assert_eq!(store.load("a1").unwrap(), vec![(3, 4)]);
    }

    #[test]
    fn the_ranks_share_the_world_file_with_the_players_data() {
        let path = std::env::temp_dir().join(format!(
            "romevi-attribute-ranks-test-{}-{}.sqlite",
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
        let data = crate::store::player_data::Store::open(&path).unwrap();
        data.save("a1", "job", "\"police\"", NOW).unwrap();
        Store::open(&path).unwrap().save("a1", 31, 70, NOW).unwrap();
        let again = Store::open(&path).unwrap().load("a1").unwrap();
        let data_again = crate::store::player_data::Store::open(&path)
            .unwrap()
            .load("a1")
            .unwrap();
        remove();
        assert_eq!(again, vec![(31, 70)]);
        assert_eq!(data_again.len(), 1);
    }
}
