// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world file (`db/world.sqlite`): the shared world's identifier, the moment its clock was
//! set and its weather, in the table `world_metadata`.
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

/// The random bytes of a world's identifier (two hex digits each).
const ID_BYTES: usize = 16;

/// What the world file keeps.
pub(crate) struct Stored {
    /// 32 lower-case hex characters, made once when the world file was new.
    pub id: String,
    /// Unix seconds when the clock was set.
    pub anchor: u64,
    /// Seconds into the day at the anchor.
    pub start: u32,
    pub weather: u32,
}

/// Opens the world file at `path` (`:memory:` works) and reads it, making a new world when it
/// has none: its clock set at the wall-clock second `wall` to `start` seconds into the day. A
/// `weather` given (server.toml's `weather` under `[world]`) replaces the stored one.
pub(crate) fn open(
    path: &Path,
    weather: Option<u32>,
    wall: u64,
    start: u32,
) -> anyhow::Result<Stored> {
    let mut db = Connection::open(path)?;
    // Answers with the mode it took (`memory` for an in-memory database).
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.execute(
        "CREATE TABLE IF NOT EXISTS world_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        [],
    )?;
    let tx = db.transaction()?;
    let read = |tx: &rusqlite::Transaction<'_>, key: &str| -> rusqlite::Result<Option<String>> {
        tx.query_row(
            "SELECT value FROM world_metadata WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
    };
    let write = |tx: &rusqlite::Transaction<'_>, key: &str, value: String| {
        tx.execute(
            "INSERT INTO world_metadata (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
    };
    if read(&tx, "id")?.is_none() {
        let mut random = [0u8; ID_BYTES];
        getrandom::fill(&mut random)
            .map_err(|error| anyhow::anyhow!("world identifier: {error}"))?;
        let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        write(&tx, "id", id)?;
        write(&tx, "anchor", wall.to_string())?;
        write(&tx, "start", start.to_string())?;
        write(&tx, "weather", "0".to_owned())?;
    }
    if let Some(weather) = weather {
        write(&tx, "weather", weather.to_string())?;
    }
    let value = |key: &str| -> anyhow::Result<String> {
        read(&tx, key)?.ok_or_else(|| anyhow::anyhow!("the world file has no {key}"))
    };
    let stored = Stored {
        id: value("id")?,
        anchor: value("anchor")?.parse()?,
        start: value("start")?.parse()?,
        weather: value("weather")?.parse()?,
    };
    tx.commit()?;
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds into the day of a new world in these tests.
    const START: u32 = 43_200;

    #[test]
    fn a_world_file_keeps_its_id_and_weather_across_opens() {
        let wall = crate::app::hub::wall_clock();
        let path = std::env::temp_dir().join(format!(
            "romevi-world-test-{}-{wall}.sqlite",
            std::process::id(),
        ));
        let remove = || {
            for suffix in ["", "-wal", "-shm"] {
                let mut name = path.clone().into_os_string();
                name.push(suffix);
                let _ = std::fs::remove_file(name);
            }
        };
        remove();
        let first = open(&path, Some(12), wall, START).unwrap();
        let second = open(&path, None, wall + 1, START).unwrap();
        remove();
        assert_eq!(first.id, second.id);
        assert_eq!(first.id.len(), 32);
        assert_eq!(second.weather, 12);
        assert_eq!(first.anchor, second.anchor);
        assert_eq!(second.start, START);
    }
}
