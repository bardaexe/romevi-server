// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks kept for portal accounts, in the server's database (table `looks`): one row an
//! account, its model and its pieces (4 bytes each, little endian).
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use romevi_session::Look;
use rusqlite::{Connection, OptionalExtension, params};

/// How long a write waits for the database's lock before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
/// The bytes of one piece in the `pieces` column.
const PIECE_BYTES: usize = std::mem::size_of::<u32>();

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The database failed (the log says why).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Failed;

fn failed(error: rusqlite::Error) -> Failed {
    error!("player", "the looks database failed: {error}");
    Failed
}

/// The kept looks, in the server's database.
pub(crate) struct Store {
    db: Mutex<Connection>,
}

impl Store {
    /// The table `looks` in the database at `path` (made when it is not there).
    pub(crate) fn open(path: &Path) -> anyhow::Result<Self> {
        Self::with(Connection::open(path)?)
    }

    /// A database of its own in memory: a server that was given no world file.
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> anyhow::Result<Self> {
        db.busy_timeout(BUSY_TIMEOUT)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS looks (
                 account TEXT PRIMARY KEY NOT NULL,
                 model INTEGER NOT NULL,
                 pieces BLOB NOT NULL,
                 updated INTEGER NOT NULL
             ) STRICT;",
        )?;
        Ok(Self { db: Mutex::new(db) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The look kept for `account` (without `account:`); none when there is none, or when the
    /// row is damaged (said in the log, and left for the owner to see).
    pub(crate) fn load(&self, account: &str) -> Result<Option<Look>, Failed> {
        let row: Option<(i64, Vec<u8>)> = self
            .lock()
            .query_row(
                "SELECT model, pieces FROM looks WHERE account = ?1",
                [account],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(failed)?;
        let Some((model, pieces)) = row else {
            return Ok(None);
        };
        let look = read(model, &pieces);
        if look.is_none() {
            warn!(
                "player",
                "the look kept for account {account} is damaged; the player joins without it"
            );
        }
        Ok(look)
    }

    /// Keep `look` (checked) for `account`, in place of the one before.
    pub(crate) fn save(&self, account: &str, look: &Look) -> Result<(), Failed> {
        let pieces: Vec<u8> = look.pieces.iter().flat_map(|p| p.to_le_bytes()).collect();
        // The column is signed: the key's bits as they are.
        let model = look.model as i64;
        self.lock()
            .execute(
                "INSERT INTO looks (account, model, pieces, updated) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account) DO UPDATE SET model = ?2, pieces = ?3, updated = ?4",
                params![account, model, pieces, now()],
            )
            .map(|_| ())
            .map_err(failed)
    }

    /// Remove the look kept for `account`; whether there was one.
    pub(crate) fn clear(&self, account: &str) -> Result<bool, Failed> {
        self.lock()
            .execute("DELETE FROM looks WHERE account = ?1", [account])
            .map(|removed| removed > 0)
            .map_err(failed)
    }

    /// Remove every kept look; how many there were.
    pub(crate) fn clear_all(&self) -> Result<usize, Failed> {
        self.lock().execute("DELETE FROM looks", []).map_err(failed)
    }
}

/// A row's look: none when it is no look (pieces not whole, or what `Look::check` refuses).
fn read(model: i64, pieces: &[u8]) -> Option<Look> {
    if pieces.len() % PIECE_BYTES != 0 {
        return None;
    }
    let pieces = pieces
        .chunks_exact(PIECE_BYTES)
        .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect();
    let look = Look::new(model as u64, pieces);
    look.check().is_ok().then_some(look)
}
