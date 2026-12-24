// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The balances in the server's database: read and changed in memory, written to the
//! file behind it (`store::world_file`), and each change kept for the resources.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::store::world_file::{Kept, WorldFile};
use crate::world::money::{Balances, Cause, Change, Changed, Purse, Refusal};

/// How many changes wait for the resources at most; older ones are dropped (a server without
/// resources never takes them).
const WAITING: usize = 4096;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The balances, in the server's database.
pub(crate) struct Store {
    db: Kept,
    /// Changes the resources have not heard yet, oldest first.
    changed: Mutex<VecDeque<Changed>>,
}

/// Makes the table when it is not there.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS money (
             account TEXT PRIMARY KEY NOT NULL,
             cash INTEGER NOT NULL CHECK (cash BETWEEN 0 AND 2147483647),
             bank INTEGER NOT NULL CHECK (bank BETWEEN 0 AND 2147483647),
             updated INTEGER NOT NULL
         ) STRICT;",
    )
}

impl Store {
    /// The table `money` in the world file (made when it is not there).
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &["money"])?,
            changed: Mutex::default(),
        })
    }

    /// A database of its own in memory: a server that was given no world file (tests, the
    /// reference's checks).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
            changed: Mutex::default(),
        })
    }

    fn read(db: &Connection, account: &str) -> rusqlite::Result<Option<Balances>> {
        db.query_row(
            "SELECT cash, bank FROM money WHERE account = ?1",
            [account],
            |row| {
                Ok(Balances {
                    cash: row.get(0)?,
                    bank: row.get(1)?,
                })
            },
        )
        .optional()
    }

    /// The balances of `account` (without `account:`); none when the server never saw it.
    pub(crate) fn balances(&self, account: &str) -> Result<Option<Balances>, Refusal> {
        Self::read(&self.db.now(), account).map_err(storage)
    }

    /// The balances of `account`, which a player has: `start` the first time.
    pub(crate) fn seen(&self, account: &str, start: Balances) -> Result<Balances, Refusal> {
        let mut tables = self.db.now();
        if let Some(found) = Self::read(&tables, account).map_err(storage)? {
            return Ok(found);
        }
        self.db
            .change_in(&mut tables, put(account, start))
            .map_err(storage)?;
        Ok(start)
    }

    /// Change `account`'s balances, all or nothing; the old and the new. An account the
    /// server never saw starts at `start`, or, without one, takes only [`Change::Both`] (from
    /// nothing). The resources hear each balance that changed, with `cause`.
    pub(crate) fn change(
        &self,
        account: &str,
        start: Option<Balances>,
        change: Change,
        cause: Cause,
    ) -> Result<(Balances, Balances), Refusal> {
        let mut tables = self.db.now();
        let found = Self::read(&tables, account).map_err(storage)?;
        let old = match (found, start, change) {
            (Some(found), _, _) => found,
            (None, Some(start), _) => start,
            (None, None, Change::Both(_)) => Balances::default(),
            (None, None, _) => return Err(Refusal::Unknown),
        };
        let new = change.apply(old)?;
        self.db
            .change_in(&mut tables, put(account, new))
            .map_err(storage)?;
        drop(tables);
        let mut waiting = self.changed.lock().unwrap_or_else(|e| e.into_inner());
        for purse in [Purse::Cash, Purse::Bank] {
            if old.of(purse) != new.of(purse) {
                if waiting.len() >= WAITING {
                    waiting.pop_front();
                }
                waiting.push_back(Changed {
                    account: account.to_owned(),
                    purse,
                    old: old.of(purse),
                    new: new.of(purse),
                    cause,
                });
            }
        }
        Ok((old, new))
    }

    /// The changes the resources have not heard yet, oldest first.
    pub(crate) fn take_changed(&self) -> Vec<Changed> {
        self.changed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

/// The change that gives `account` these balances, whatever it had: the file ends with the ones
/// the players were told.
fn put(
    account: &str,
    balances: Balances,
) -> impl Fn(&mut Connection) -> rusqlite::Result<usize> + Send + use<> {
    let (account, now) = (account.to_owned(), now());
    move |db| {
        db.execute(
            "INSERT INTO money (account, cash, bank, updated) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(account) DO UPDATE SET cash = ?2, bank = ?3, updated = ?4",
            params![account, balances.cash, balances.bank, now],
        )
    }
}

fn storage(error: rusqlite::Error) -> Refusal {
    error!("money", "the money database failed: {error}");
    Refusal::Storage
}
