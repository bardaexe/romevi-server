// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The anti-cheat's flags and the signals they came from, by profile, in the world file
//! (`db/world.sqlite`, tables `anticheat_flags` and `anticheat_signals`). A signal is kept
//! [`KEPT_MS`]; a flag until it fades or is cleared.
use super::world_file::{Kept, WorldFile};
use rusqlite::{Connection, params};
use std::sync::Arc;

/// How long a signal is kept: 90 days, in milliseconds.
pub(crate) const KEPT_MS: u64 = 90 * 24 * 60 * 60 * 1000;
/// The most signals kept of one profile; past it the oldest go.
const MOST_SIGNALS: u32 = 1000;

/// One flag, its words as the anti-cheat's side spells them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Flag {
    pub(crate) account: u64,
    pub(crate) category: String,
    pub(crate) state: String,
    pub(crate) count: u32,
    /// Unix milliseconds.
    pub(crate) first_at: u64,
    pub(crate) last_at: u64,
    /// The time still to be played until it fades, in milliseconds; none while it stays.
    pub(crate) fades_in: Option<u64>,
}

/// One signal: the record as it came, and what a resource added in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Signal {
    pub(crate) id: [u8; 16],
    pub(crate) account: u64,
    /// Unix milliseconds.
    pub(crate) at: u64,
    pub(crate) record: Vec<u8>,
    pub(crate) words: Option<String>,
}

pub(crate) struct Store {
    db: Kept,
}

/// SQLite's integers are signed: a profile's id keeps its bits.
fn signed(value: u64) -> i64 {
    value.cast_signed()
}

/// Makes the tables when they are not there.
fn prepare(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS anticheat_flags (
             account INTEGER NOT NULL,
             category TEXT NOT NULL,
             state TEXT NOT NULL,
             count INTEGER NOT NULL,
             first_at INTEGER NOT NULL,
             last_at INTEGER NOT NULL,
             fades_in INTEGER,
             PRIMARY KEY (account, category)
         ) STRICT;
         CREATE TABLE IF NOT EXISTS anticheat_signals (
             id BLOB NOT NULL PRIMARY KEY,
             account INTEGER NOT NULL,
             at INTEGER NOT NULL,
             record BLOB NOT NULL,
             words TEXT
         ) STRICT;
         CREATE INDEX IF NOT EXISTS anticheat_signals_of ON anticheat_signals (account, at);",
    )
}

impl Store {
    /// The tables in the world file (made when they are not there), without the signals too old
    /// at `now` (Unix milliseconds).
    pub(crate) fn open(file: &Arc<WorldFile>, now: u64) -> anyhow::Result<Self> {
        let store = Self {
            db: Kept::open(file, prepare, &["anticheat_flags"])?,
        };
        let oldest = signed(now.saturating_sub(KEPT_MS));
        store.db.record(move |db| {
            db.execute("DELETE FROM anticheat_signals WHERE at < ?1", [oldest])
                .map(|_| ())
        })?;
        Ok(store)
    }

    /// A database of its own in memory: a server that was given no world file (tests).
    pub(crate) fn memory() -> anyhow::Result<Self> {
        Ok(Self {
            db: Kept::memory(prepare)?,
        })
    }

    /// Every flag kept.
    pub(crate) fn flags(&self) -> rusqlite::Result<Vec<Flag>> {
        let db = self.db.now();
        let mut statement = db.prepare(
            "SELECT account, category, state, count, first_at, last_at, fades_in \
             FROM anticheat_flags ORDER BY account, category",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Flag {
                account: row.get::<_, i64>(0)?.cast_unsigned(),
                category: row.get(1)?,
                state: row.get(2)?,
                count: row.get(3)?,
                first_at: row.get::<_, i64>(4)?.cast_unsigned(),
                last_at: row.get::<_, i64>(5)?.cast_unsigned(),
                fades_in: row.get::<_, Option<i64>>(6)?.map(i64::cast_unsigned),
            })
        })?;
        rows.collect()
    }

    /// Keeps `flag` in place of the profile's one in its category.
    pub(crate) fn keep(&self, flag: &Flag) -> rusqlite::Result<()> {
        let flag = flag.clone();
        self.db.change(move |db| {
            db.execute(
                "INSERT OR REPLACE INTO anticheat_flags \
                 (account, category, state, count, first_at, last_at, fades_in) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    signed(flag.account),
                    flag.category,
                    flag.state,
                    flag.count,
                    signed(flag.first_at),
                    signed(flag.last_at),
                    flag.fades_in.map(signed),
                ],
            )
        })?;
        Ok(())
    }

    /// Forgets the flag of `account` in `category`.
    pub(crate) fn forget(&self, account: u64, category: &str) -> rusqlite::Result<()> {
        let category = category.to_owned();
        self.db.change(move |db| {
            db.execute(
                "DELETE FROM anticheat_flags WHERE account = ?1 AND category = ?2",
                params![signed(account), category],
            )
        })?;
        Ok(())
    }

    /// Records `signal`; one recorded before stays as it is. A profile's oldest go past
    /// [`MOST_SIGNALS`].
    pub(crate) fn record(&self, signal: &Signal) -> rusqlite::Result<()> {
        let signal = signal.clone();
        self.db.record(move |db| {
            db.execute(
                "INSERT OR IGNORE INTO anticheat_signals (id, account, at, record, words) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    signal.id,
                    signed(signal.account),
                    signed(signal.at),
                    signal.record,
                    signal.words,
                ],
            )?;
            db.execute(
                "DELETE FROM anticheat_signals WHERE account = ?1 AND id NOT IN \
                 (SELECT id FROM anticheat_signals WHERE account = ?1 ORDER BY at DESC LIMIT ?2)",
                params![signed(signal.account), MOST_SIGNALS],
            )
            .map(|_| ())
        })
    }

    /// The signals recorded of `account`, the oldest first: for the tests.
    #[cfg(test)]
    pub(crate) fn signals(&self, account: u64) -> Vec<Signal> {
        let read = |db: &Connection| {
            let mut statement = db.prepare(
                "SELECT id, at, record, words FROM anticheat_signals WHERE account = ?1 ORDER BY at",
            )?;
            let rows = statement.query_map([signed(account)], |row| {
                Ok(Signal {
                    id: row.get(0)?,
                    account,
                    at: row.get::<_, i64>(1)?.cast_unsigned(),
                    record: row.get(2)?,
                    words: row.get(3)?,
                })
            })?;
            rows.collect()
        };
        self.db.recorded(read).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::world_file::TestWorld;

    fn flag(account: u64, category: &str) -> Flag {
        Flag {
            account,
            category: category.to_owned(),
            state: "watch".to_owned(),
            count: 1,
            first_at: 5,
            last_at: 6,
            fades_in: Some(7),
        }
    }

    fn signal(number: u64) -> Signal {
        let mut id = [0; 16];
        id[..8].copy_from_slice(&number.to_le_bytes());
        Signal {
            id,
            account: u64::MAX,
            at: number,
            record: vec![1, 2],
            words: None,
        }
    }

    #[test]
    fn a_flag_is_kept_by_profile_and_category_until_it_is_forgotten() {
        let store = Store::memory().unwrap();
        // A profile's id uses all its bits.
        store.keep(&flag(u64::MAX, "combat")).unwrap();
        store.keep(&flag(1, "combat")).unwrap();
        let stays = Flag {
            state: "confirmed".to_owned(),
            fades_in: None,
            ..flag(1, "combat")
        };
        store.keep(&stays).unwrap();
        store.forget(u64::MAX, "movement").unwrap();
        assert_eq!(
            store.flags().unwrap(),
            [flag(u64::MAX, "combat"), stays.clone()]
        );
        store.forget(u64::MAX, "combat").unwrap();
        assert_eq!(store.flags().unwrap(), [stays]);
    }

    #[test]
    fn a_signal_is_recorded_once_and_the_oldest_go() {
        let store = Store::memory().unwrap();
        for number in 0..=u64::from(MOST_SIGNALS) {
            store.record(&signal(number)).unwrap();
        }
        let again = Signal {
            words: Some("other".to_owned()),
            ..signal(9)
        };
        store.record(&again).unwrap();
        let kept = store.signals(u64::MAX);
        assert_eq!(kept.len(), MOST_SIGNALS as usize);
        assert_eq!((kept[0].at, &kept[8].words), (1, &None));
    }

    #[test]
    fn old_signals_go_when_the_store_opens() {
        let world = TestWorld::new("flags");
        let store = Store::open(&world.open(), 0).unwrap();
        store.record(&signal(10)).unwrap();
        store.record(&signal(KEPT_MS)).unwrap();
        drop(store);
        let store = Store::open(&world.open(), KEPT_MS + 11).unwrap();
        assert_eq!(store.signals(u64::MAX).len(), 1);
    }
}
