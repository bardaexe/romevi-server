// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The personal vehicles in the world file (`db/world.sqlite`): a row for each kept one, and the
//! last number given, so that no number comes back for another vehicle. They are read at the
//! start only; the [`super::Book`] is what the server works with.

use std::sync::Arc;

use rusqlite::{Connection, params};

use super::record::Record;
use crate::store::world_file::{Kept, WorldFile};

/// The rows of the kept vehicles.
pub(crate) struct Store {
    db: Kept,
}

/// Makes the tables when they are not there.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS personal_vehicles (
             id INTEGER PRIMARY KEY,
             owner TEXT NOT NULL,
             record TEXT NOT NULL,
             updated INTEGER NOT NULL
         ) STRICT;
         CREATE TABLE IF NOT EXISTS personal_vehicle_numbers (
             only_row INTEGER PRIMARY KEY CHECK (only_row = 1),
             last INTEGER NOT NULL
         ) STRICT;",
    )
}

impl Store {
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &[])?,
        })
    }

    /// In memory alone: a server that was given no world file (tests).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// Every kept vehicle by its number, and the last number given.
    pub(crate) fn load(&self) -> rusqlite::Result<(Vec<(u64, Record)>, u64)> {
        self.db.recorded(|db| {
            let last = db.query_row(
                "SELECT max(coalesce((SELECT max(id) FROM personal_vehicles), 0),
                            coalesce((SELECT last FROM personal_vehicle_numbers), 0))",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            let mut statement = db.prepare("SELECT id, record FROM personal_vehicles")?;
            let rows = statement
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((
                rows.into_iter().filter_map(read).collect(),
                last.unsigned_abs(),
            ))
        })
    }

    /// Keeps `record` as vehicle `id`; `now` is the wall clock's Unix seconds.
    pub(crate) fn save(&self, id: u64, record: &Record, now: u64) {
        let Ok(text) = serde_json::to_string(record) else {
            return;
        };
        let (id, owner, now) = (id.cast_signed(), record.owner.clone(), now.cast_signed());
        said(self.db.record(move |db| {
            db.execute(
                "INSERT INTO personal_vehicles (id, owner, record, updated)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET owner = excluded.owner,
                     record = excluded.record, updated = excluded.updated",
                params![id, owner, text, now],
            )?;
            db.execute(
                "INSERT INTO personal_vehicle_numbers (only_row, last) VALUES (1, ?1)
                 ON CONFLICT(only_row) DO UPDATE SET last = max(last, excluded.last)",
                [id],
            )?;
            Ok(())
        }));
    }

    pub(crate) fn remove(&self, id: u64) {
        let id = id.cast_signed();
        said(self.db.record(move |db| {
            db.execute("DELETE FROM personal_vehicles WHERE id = ?1", [id])
                .map(|_| ())
        }));
    }
}

/// A row as a vehicle. One the file does not hold right is left there and said.
fn read((id, text): (i64, String)) -> Option<(u64, Record)> {
    let record = serde_json::from_str::<Record>(&text)
        .ok()
        .filter(Record::valid);
    if record.is_none() {
        warn!(
            "world",
            "personal vehicle {id} in the world file cannot be read; it is left out"
        );
    }
    Some((id.unsigned_abs(), record?))
}

fn said(kept: rusqlite::Result<()>) {
    if let Err(error) = kept {
        error!("world", "a personal vehicle was not kept: {error}");
    }
}
