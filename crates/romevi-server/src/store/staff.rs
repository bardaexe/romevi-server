// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server's staff keep about players, in the world file (`db/world.sqlite`): their notes
//! (`player_notes`) and what was done to a player by hand (`player_actions`). By profile. It stays
//! on the server's machine: the portal passes it to the page that asks and keeps none of it.
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::world_file::{Kept, WorldFile};

/// The most notes on one player; one more takes the oldest's place.
const MOST_NOTES: i64 = 100;
/// The most actions kept, of all players together.
const MOST_ACTIONS: i64 = 20_000;
/// The most actions read for one player.
const MOST_READ: i64 = 100;

/// One note.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Note {
    pub(crate) id: i64,
    /// Unix seconds.
    pub(crate) at: i64,
    pub(crate) by: String,
    pub(crate) text: String,
}

/// One thing done to a player.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Done {
    pub(crate) at: i64,
    pub(crate) by: String,
    /// `warn`, `kick`, `ban` or `unban`.
    pub(crate) action: String,
    pub(crate) reason: String,
}

/// The two tables.
pub(crate) struct Store {
    db: Kept,
}

fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS player_notes (
             id INTEGER PRIMARY KEY, profile TEXT NOT NULL, at INTEGER NOT NULL,
             by TEXT NOT NULL, text TEXT NOT NULL
         ) STRICT;
         CREATE INDEX IF NOT EXISTS player_notes_profile ON player_notes (profile);
         CREATE TABLE IF NOT EXISTS player_actions (
             id INTEGER PRIMARY KEY, profile TEXT NOT NULL, at INTEGER NOT NULL,
             by TEXT NOT NULL, action TEXT NOT NULL, reason TEXT NOT NULL
         ) STRICT;
         CREATE INDEX IF NOT EXISTS player_actions_profile ON player_actions (profile);",
    )
}

impl Store {
    pub(crate) fn open(file: &Arc<WorldFile>) -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::open(file, prepare, &["player_notes", "player_actions"])?,
        })
    }

    /// Tables of their own in memory (tests).
    #[cfg(test)]
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// The notes on `profile`, newest first.
    pub(crate) fn notes(&self, profile: u64) -> rusqlite::Result<Vec<Note>> {
        let db = self.db.now();
        let mut asked = db.prepare(
            "SELECT id, at, by, text FROM player_notes WHERE profile = ?1 ORDER BY id DESC",
        )?;
        let rows = asked.query_map([profile.to_string()], |row| {
            Ok(Note {
                id: row.get(0)?,
                at: row.get(1)?,
                by: row.get(2)?,
                text: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub(crate) fn note(&self, profile: u64, by: &str, text: &str, at: i64) -> rusqlite::Result<()> {
        let (profile, by, text) = (profile.to_string(), by.to_owned(), text.to_owned());
        let id = next_id(&self.db.now(), "player_notes")?;
        self.db.change(move |db| {
            db.execute(
                "INSERT INTO player_notes (id, profile, at, by, text) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, profile, at, by, text],
            )?;
            db.execute(
                "DELETE FROM player_notes WHERE profile = ?1 AND id NOT IN \
                 (SELECT id FROM player_notes WHERE profile = ?1 ORDER BY id DESC LIMIT ?2)",
                params![profile, MOST_NOTES],
            )
        })?;
        Ok(())
    }

    /// Removes the note `id` on `profile`: whether it was there.
    pub(crate) fn forget(&self, profile: u64, id: i64) -> rusqlite::Result<bool> {
        let profile = profile.to_string();
        let gone = self.db.change(move |db| {
            db.execute(
                "DELETE FROM player_notes WHERE profile = ?1 AND id = ?2",
                params![profile, id],
            )
        })?;
        Ok(gone > 0)
    }

    /// What was done to `profile`, newest first.
    pub(crate) fn done(&self, profile: u64) -> rusqlite::Result<Vec<Done>> {
        let db = self.db.now();
        let mut asked = db.prepare(
            "SELECT at, by, action, reason FROM player_actions WHERE profile = ?1 \
             ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = asked.query_map(params![profile.to_string(), MOST_READ], |row| {
            Ok(Done {
                at: row.get(0)?,
                by: row.get(1)?,
                action: row.get(2)?,
                reason: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub(crate) fn record(&self, profile: u64, done: Done) -> rusqlite::Result<()> {
        let profile = profile.to_string();
        let id = next_id(&self.db.now(), "player_actions")?;
        self.db.change(move |db| {
            db.execute(
                "INSERT INTO player_actions (id, profile, at, by, action, reason) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, profile, done.at, done.by, done.action, done.reason],
            )?;
            db.execute(
                "DELETE FROM player_actions WHERE id <= ?1",
                [id - MOST_ACTIONS],
            )
        })?;
        Ok(())
    }
}

/// The id after the last one of `table`: chosen here, so memory and the file agree.
fn next_id(db: &Connection, table: &str) -> rusqlite::Result<i64> {
    let last: Option<i64> = db
        .query_row(&format!("SELECT MAX(id) FROM {table}"), [], |row| {
            row.get(0)
        })
        .optional()?
        .flatten();
    Ok(last.unwrap_or(0) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_and_actions_are_the_players_own_and_the_oldest_notes_go() {
        let store = Store::memory().unwrap();
        for number in 0..=MOST_NOTES {
            store.note(7, "Ana", &number.to_string(), number).unwrap();
        }
        store.note(8, "Ana", "another player", 1).unwrap();
        let notes = store.notes(7).unwrap();
        assert_eq!(notes.len() as i64, MOST_NOTES);
        assert_eq!(notes[0].text, MOST_NOTES.to_string());
        assert!(!store.forget(8, notes[0].id).unwrap());
        assert!(store.forget(7, notes[0].id).unwrap());
        assert_eq!(store.notes(8).unwrap().len(), 1);

        let done = |action: &str| Done {
            at: 5,
            by: "Ana".into(),
            action: action.into(),
            reason: String::new(),
        };
        store.record(7, done("warn")).unwrap();
        store.record(7, done("kick")).unwrap();
        let read = store.done(7).unwrap();
        assert_eq!((read[0].action.as_str(), read.len()), ("kick", 2));
        assert!(store.done(8).unwrap().is_empty());
    }
}
