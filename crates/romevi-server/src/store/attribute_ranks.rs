// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character attribute ranks resources set for players (`player:SetAttributeRank`): one row
//! per portal account and attribute, in the world file (`db/world.sqlite`, table
//! `attribute_ranks`). Each server has its own file, so a player has the ranks of each server
//! there only. An account with no row has the game's own ranks.
use super::world_file::{Kept, WorldFile};
use rusqlite::{Connection, params};
use std::sync::Arc;

/// The kept attribute ranks.
pub(crate) struct Store {
    db: Kept,
}

/// Makes the table when it is not there.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS attribute_ranks (
             account TEXT NOT NULL,
             attribute INTEGER NOT NULL,
             rank INTEGER NOT NULL,
             updated INTEGER NOT NULL,
             PRIMARY KEY (account, attribute)
         ) STRICT;",
    )
}

impl Store {
    /// The table `attribute_ranks` in the world file (made when it is not there).
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &["attribute_ranks"])?,
        })
    }

    /// A database of its own in memory: a server that was given no world file (tests).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// Every rank kept for `account` (without `account:`), as `(attribute, rank)`, by attribute.
    /// A row whose numbers are no attribute or rank (a file edited by hand) is left out.
    pub(crate) fn load(&self, account: &str) -> rusqlite::Result<Vec<(u8, u8)>> {
        let db = self.db.now();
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
        let account = account.to_owned();
        self.db.change(move |db| {
            db.execute(
                "INSERT INTO attribute_ranks (account, attribute, rank, updated) \
                 VALUES (?1, ?2, ?3, ?4) ON CONFLICT(account, attribute) \
                 DO UPDATE SET rank = excluded.rank, updated = excluded.updated",
                params![account, attribute, rank, now],
            )
        })?;
        Ok(())
    }

    /// Forgets `attribute` of `account`; nothing happens when it was not kept.
    pub(crate) fn remove(&self, account: &str, attribute: u8) -> rusqlite::Result<()> {
        let account = account.to_owned();
        self.db.change(move |db| {
            db.execute(
                "DELETE FROM attribute_ranks WHERE account = ?1 AND attribute = ?2",
                params![account, attribute],
            )
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::world_file::TestWorld;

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
            .db
            .now()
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
        let world = TestWorld::new("attribute-ranks");
        {
            let file = world.open();
            let data = crate::store::player_data::Store::open(&file).unwrap();
            data.save("a1", "job", "\"police\"", NOW).unwrap();
            let ranks = Store::open(&file).unwrap();
            ranks.save("a1", 31, 70, NOW).unwrap();
        }
        let file = world.open();
        let again = Store::open(&file).unwrap().load("a1").unwrap();
        let data = crate::store::player_data::Store::open(&file).unwrap();
        assert_eq!(again, vec![(31, 70)]);
        assert_eq!(data.load("a1").unwrap().len(), 1);
    }
}
