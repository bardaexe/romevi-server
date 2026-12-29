// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks kept for portal accounts, in the server's database (table `looks`): one row an
//! account, its model, its pieces (4 bytes each, little endian) and the colours of the pieces
//! not in their normal one (`variants`: a piece and its key, 4 bytes each; null for none, as in
//! the rows kept before colours were), and its height in centimetres (`height`; null for none).
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use romevi_session::Look;
use rusqlite::{Connection, OptionalExtension, params};

use crate::resources::in_order;
use crate::store::world_file::{Kept, WorldFile};

/// The bytes of one piece in the `pieces` column.
const PIECE_BYTES: usize = std::mem::size_of::<u32>();
/// The bytes of one colour in the `variants` column: a piece and its key.
const VARIANT_BYTES: usize = 2 * PIECE_BYTES;
/// The columns added after the table's first shape, in the order they came, and their types.
const LATER_COLUMNS: [(&str, &str); 2] = [("variants", "BLOB"), ("height", "INTEGER")];

/// A row as it is read: the model, the pieces, the colours and the height.
type Row = (i64, Vec<u8>, Option<Vec<u8>>, Option<i64>);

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
    db: Kept,
}

/// Makes the table when it is not there, and the columns an older server's does not have: its
/// rows keep none.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS looks (
             account TEXT PRIMARY KEY NOT NULL,
             model INTEGER NOT NULL,
             pieces BLOB NOT NULL,
             updated INTEGER NOT NULL
         ) STRICT;",
    )?;
    for (column, kind) in LATER_COLUMNS {
        let there: bool = db.query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('looks') WHERE name = ?1",
            [column],
            |row| row.get(0),
        )?;
        if !there {
            db.execute_batch(&format!("ALTER TABLE looks ADD COLUMN {column} {kind};"))?;
        }
    }
    Ok(())
}

impl Store {
    /// The table `looks` in the world file (made when it is not there).
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &["looks"])?,
        })
    }

    /// A database of its own in memory: a server that was given no world file.
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// The look kept for `account` (without `account:`); none when there is none, or when the
    /// row is damaged (said in the log, and left for the owner to see).
    pub(crate) fn load(&self, account: &str) -> Result<Option<Look>, Failed> {
        let row: Option<Row> = self
            .db
            .now()
            .query_row(
                "SELECT model, pieces, variants, height FROM looks WHERE account = ?1",
                [account],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(failed)?;
        let Some((model, pieces, variants, height)) = row else {
            return Ok(None);
        };
        let look = read(
            model,
            &pieces,
            variants.as_deref().unwrap_or_default(),
            height.unwrap_or_default(),
        );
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
        let variants: Option<Vec<u8>> = (!look.variants.is_empty()).then(|| {
            look.variants
                .iter()
                .flat_map(|(piece, key)| [piece.to_le_bytes(), key.to_le_bytes()])
                .flatten()
                .collect()
        });
        let height = (look.height != 0).then_some(look.height);
        // The column is signed: the key's bits as they are.
        let model = look.model as i64;
        let (account, now) = (account.to_owned(), now());
        self.db
            .change(move |db| {
                db.execute(
                    "INSERT INTO looks (account, model, pieces, variants, height, updated)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(account) DO UPDATE
                     SET model = ?2, pieces = ?3, variants = ?4, height = ?5, updated = ?6",
                    params![account, model, pieces, variants, height, now],
                )
            })
            .map(|_| ())
            .map_err(failed)
    }

    /// Remove the look kept for `account`; whether there was one.
    pub(crate) fn clear(&self, account: &str) -> Result<bool, Failed> {
        let account = account.to_owned();
        self.db
            .change(move |db| db.execute("DELETE FROM looks WHERE account = ?1", [&account]))
            .map(|removed| removed > 0)
            .map_err(failed)
    }

    /// Remove every kept look; how many there were.
    pub(crate) fn clear_all(&self) -> Result<usize, Failed> {
        self.db
            .change(|db| db.execute("DELETE FROM looks", []))
            .map_err(failed)
    }
}

/// A row's look: none when it is no look (pieces or colours not whole, or what `Look::check`
/// refuses).
fn read(model: i64, pieces: &[u8], variants: &[u8], height: i64) -> Option<Look> {
    let (whole, rest) = pieces.as_chunks::<PIECE_BYTES>();
    let (colours, colours_rest) = variants.as_chunks::<VARIANT_BYTES>();
    if !rest.is_empty() || !colours_rest.is_empty() {
        return None;
    }
    let pieces = whole
        .iter()
        .map(|bytes| u32::from_le_bytes(*bytes))
        .collect();
    // One kept before the pieces were put in the order they go on in.
    let pieces = in_order(pieces);
    let variants = colours
        .iter()
        .map(|bytes| {
            let (piece, key) = bytes.split_at(PIECE_BYTES);
            (word(piece), word(key))
        })
        .collect();
    let look = Look::with_variants(model as u64, pieces, variants)
        .with_height(u16::try_from(height).ok()?);
    look.check().is_ok().then_some(look)
}

/// Four little-endian bytes as a number.
fn word(bytes: &[u8]) -> u32 {
    let mut word = [0u8; PIECE_BYTES];
    word.copy_from_slice(bytes);
    u32::from_le_bytes(word)
}
