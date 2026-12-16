// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The balances in the server's database: one transaction a change, and each change kept for
//! the resources.
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::world::money::{Balances, Cause, Change, Changed, Purse, Refusal};

/// How many changes wait for the resources at most; older ones are dropped (a server without
/// resources never takes them).
const WAITING: usize = 4096;
/// How long a write waits for the database's lock before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The balances, in the server's database.
pub(crate) struct Store {
    pub(super) db: Mutex<Connection>,
    /// Changes the resources have not heard yet, oldest first.
    changed: Mutex<VecDeque<Changed>>,
}

impl Store {
    /// The table `money` in the database at `path` (made when it is not there).
    pub(crate) fn open(path: &Path) -> anyhow::Result<Self> {
        Self::with(Connection::open(path)?)
    }

    /// A database of its own in memory: a server that was given no world file (tests, the
    /// reference's checks).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> anyhow::Result<Self> {
        db.busy_timeout(BUSY_TIMEOUT)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS money (
                 account TEXT PRIMARY KEY NOT NULL,
                 cash INTEGER NOT NULL CHECK (cash BETWEEN 0 AND 2147483647),
                 bank INTEGER NOT NULL CHECK (bank BETWEEN 0 AND 2147483647),
                 updated INTEGER NOT NULL
             ) STRICT;",
        )?;
        Ok(Self {
            db: Mutex::new(db),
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
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        Self::read(&db, account).map_err(storage)
    }

    /// The balances of `account`, which a player has: `start` the first time.
    pub(crate) fn seen(&self, account: &str, start: Balances) -> Result<Balances, Refusal> {
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let found = (|| {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let found = match Self::read(&tx, account)? {
                Some(found) => found,
                None => {
                    insert(&tx, account, start)?;
                    start
                }
            };
            tx.commit()?;
            Ok(found)
        })();
        found.map_err(storage)
    }

    /// Change `account`'s balances in one transaction; the old and the new. An account the
    /// server never saw starts at `start`, or, without one, takes only [`Change::Both`] (from
    /// nothing). The resources hear each balance that changed, with `cause`.
    pub(crate) fn change(
        &self,
        account: &str,
        start: Option<Balances>,
        change: Change,
        cause: Cause,
    ) -> Result<(Balances, Balances), Refusal> {
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage)?;
        let found = Self::read(&tx, account).map_err(storage)?;
        let old = match (found, start, change) {
            (Some(found), _, _) => found,
            (None, Some(start), _) => start,
            (None, None, Change::Both(_)) => Balances::default(),
            (None, None, _) => return Err(Refusal::Unknown),
        };
        let new = change.apply(old)?;
        let written = if found.is_some() {
            tx.execute(
                "UPDATE money SET cash = ?2, bank = ?3, updated = ?4 WHERE account = ?1",
                params![account, new.cash, new.bank, now()],
            )
            .map(drop)
        } else {
            insert(&tx, account, new)
        };
        written.and_then(|()| tx.commit()).map_err(storage)?;
        drop(db);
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

fn insert(db: &Connection, account: &str, balances: Balances) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO money (account, cash, bank, updated) VALUES (?1, ?2, ?3, ?4)",
        params![account, balances.cash, balances.bank, now()],
    )
    .map(drop)
}

fn storage(error: rusqlite::Error) -> Refusal {
    error!("money", "the money database failed: {error}");
    Refusal::Storage
}
