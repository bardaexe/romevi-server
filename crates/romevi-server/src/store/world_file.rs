// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world file (`db/world.sqlite`) as the server's stores use it: each store's tables are held
//! in memory ([`Kept`]), where they are read and changed at once, and one writer (`super::writer`)
//! makes the same changes in the file, in the same order for all of them. No answer to a player
//! waits for the disk, and what a killed server loses is always the latest changes, never one
//! from between two that are kept.
use super::writer::{Target, Writer};
use anyhow::Context;
use rusqlite::{Connection, ErrorCode};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

/// How long a write waits for the file's lock (another program has the file open) before it is
/// tried again.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// The path of a database in memory, as SQLite names it.
const IN_MEMORY: &str = ":memory:";

/// A change, made once in memory and once in the file.
type Job = Box<dyn Fn(&mut Connection) -> rusqlite::Result<()> + Send>;

/// The world file, open, with its writer.
pub(crate) struct WorldFile {
    path: PathBuf,
    writer: Writer<Job>,
}

fn connection(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    // Answers with the mode it took (`memory` for an in-memory database).
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    Ok(db)
}

impl WorldFile {
    /// The file at `path`, made when it is not there.
    pub(crate) fn open(path: &Path) -> anyhow::Result<Arc<Self>> {
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy();
        let writer = Writer::start(name.into_owned(), File(connection(path)?))?;
        Ok(Arc::new(Self {
            path: path.to_owned(),
            writer,
        }))
    }

    /// The file itself, for what is read once at the start.
    fn direct(&self) -> rusqlite::Result<Connection> {
        connection(&self.path)
    }

    /// The last save, when the server stops ([`Writer::finish`]).
    pub(crate) fn finish(&self) {
        self.writer.finish();
    }

    /// Waits until what was given so far is in the file.
    #[cfg(test)]
    pub(crate) fn flush(&self) {
        assert!(self.writer.flush());
    }
}

/// The writer's side of the file.
struct File(Connection);

impl Target for File {
    type Job = Job;

    /// All of `jobs` in one transaction.
    fn write(&mut self, jobs: &mut VecDeque<Job>) -> Result<(), String> {
        let done = together(&mut self.0, jobs);
        if done.is_err() && !self.0.is_autocommit() {
            let _ = self.0.execute_batch("ROLLBACK");
        }
        done.map_err(|error| error.to_string())?;
        jobs.clear();
        Ok(())
    }
}

fn together(db: &mut Connection, jobs: &VecDeque<Job>) -> rusqlite::Result<()> {
    db.execute_batch("BEGIN IMMEDIATE")?;
    for job in jobs {
        match job(db) {
            Ok(()) => {}
            Err(error) if passes(&error) => return Err(error),
            // It would fail every time and hold back all that comes after it.
            Err(error) => error!("server", "a change was not saved: {error}"),
        }
    }
    db.execute_batch("COMMIT")
}

/// Whether what `error` says may be over at the next try: the disk's, not the change's.
fn passes(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(
            ErrorCode::DatabaseBusy
                | ErrorCode::DatabaseLocked
                | ErrorCode::SystemIoFailure
                | ErrorCode::DiskFull
                | ErrorCode::CannotOpen
                | ErrorCode::OutOfMemory
                | ErrorCode::ReadOnly
                | ErrorCode::PermissionDenied
        )
    )
}

/// A store's tables, in memory, and the file they are kept in (none for a server that was given
/// no world file).
pub(crate) struct Kept {
    memory: Mutex<Connection>,
    file: Option<Arc<WorldFile>>,
}

impl Kept {
    /// The tables `prepare` makes in `file` (when they are not there), those named in `tables`
    /// read into memory. The others are only ever written ([`Kept::record`]).
    pub(crate) fn open(
        file: &Arc<WorldFile>,
        prepare: impl Fn(&Connection) -> rusqlite::Result<()>,
        tables: &[&str],
    ) -> anyhow::Result<Self> {
        // A world that is in memory itself has no file to write to.
        if file.path == Path::new(IN_MEMORY) {
            return Self::memory(prepare);
        }
        prepare(&file.direct()?)?;
        let memory = Connection::open_in_memory()?;
        prepare(&memory)?;
        let path = file.path.to_str().context("the world file's path")?;
        memory.execute("ATTACH ?1 AS kept", [path])?;
        for table in tables {
            memory.execute(
                &format!("INSERT INTO main.{table} SELECT * FROM kept.{table}"),
                [],
            )?;
        }
        memory.execute_batch("DETACH kept")?;
        Ok(Self {
            memory: Mutex::new(memory),
            file: Some(Arc::clone(file)),
        })
    }

    /// The same tables in memory alone.
    pub(crate) fn memory(
        prepare: impl Fn(&Connection) -> rusqlite::Result<()>,
    ) -> anyhow::Result<Self> {
        let memory = Connection::open_in_memory()?;
        prepare(&memory)?;
        Ok(Self {
            memory: Mutex::new(memory),
            file: None,
        })
    }

    /// The tables as they are now.
    pub(crate) fn now(&self) -> MutexGuard<'_, Connection> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes `change` now, and in the file when its turn comes.
    pub(crate) fn change<T>(
        &self,
        change: impl Fn(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> rusqlite::Result<T> {
        self.change_in(&mut self.now(), change)
    }

    /// [`Kept::change`] for a caller that has read the tables and still holds them: nothing
    /// changed in between, and the file's changes keep the order memory's were made in.
    pub(crate) fn change_in<T>(
        &self,
        tables: &mut MutexGuard<'_, Connection>,
        change: impl Fn(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> rusqlite::Result<T> {
        let made = change(tables)?;
        if let Some(file) = &self.file {
            file.writer.give(Box::new(move |db| change(db).map(|_| ())));
        }
        Ok(made)
    }

    /// Makes `change` in the file alone: for tables nobody reads while the server runs.
    pub(crate) fn record(
        &self,
        change: impl Fn(&mut Connection) -> rusqlite::Result<()> + Send + 'static,
    ) -> rusqlite::Result<()> {
        match &self.file {
            Some(file) => {
                file.writer.give(Box::new(change));
                Ok(())
            }
            None => change(&mut self.now()),
        }
    }

    /// Reads what [`Kept::record`] wrote, from the file itself: at the start only.
    pub(crate) fn recorded<T>(
        &self,
        read: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        match &self.file {
            Some(file) => {
                #[cfg(test)]
                file.flush();
                read(&file.direct()?)
            }
            None => read(&self.now()),
        }
    }
}

/// A world file of a test's own, removed when dropped.
#[cfg(test)]
pub(crate) struct TestWorld(pub(crate) PathBuf);

#[cfg(test)]
impl TestWorld {
    pub(crate) fn new(what: &str) -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-{what}-{}.sqlite", u64::from_le_bytes(random));
        Self(std::env::temp_dir().join(name))
    }

    pub(crate) fn open(&self) -> Arc<WorldFile> {
        WorldFile::open(&self.0).unwrap()
    }

    /// Another program that has the file locked until the connection is dropped: every write
    /// waits, as on a disk that does not answer.
    pub(crate) fn stalled(&self) -> Connection {
        let other = connection(&self.0).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        other
    }
}

#[cfg(test)]
impl Drop for TestWorld {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut name = self.0.clone().into_os_string();
            name.push(suffix);
            let _ = std::fs::remove_file(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn prepare(db: &Connection) -> rusqlite::Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS things (name TEXT PRIMARY KEY, n INTEGER)")
    }

    fn put(kept: &Kept, name: &'static str, n: i64) -> rusqlite::Result<usize> {
        kept.change(move |db| {
            db.execute(
                "INSERT OR REPLACE INTO things VALUES (?1, ?2)",
                rusqlite::params![name, n],
            )
        })
    }

    fn all(db: &Connection) -> Vec<(String, i64)> {
        db.prepare("SELECT name, n FROM things ORDER BY name")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn changes_are_seen_at_once_while_the_file_stalls_and_are_in_it_after() {
        let world = TestWorld::new("stalled");
        let file = world.open();
        let kept = Kept::open(&file, prepare, &["things"]).unwrap();
        put(&kept, "a", 1).unwrap();
        file.flush();

        let stall = world.stalled();
        let began = Instant::now();
        put(&kept, "a", 2).unwrap();
        put(&kept, "b", 3).unwrap();
        let expected = [("a".to_owned(), 2), ("b".to_owned(), 3)];
        assert_eq!(all(&kept.now()), expected);
        assert!(began.elapsed() < Duration::from_secs(1));
        assert_eq!(all(&stall), [("a".to_owned(), 1)]);

        drop(stall);
        drop(kept);
        // The last one that holds the file writes what waits.
        drop(file);
        let again = Kept::open(&world.open(), prepare, &["things"]).unwrap();
        assert_eq!(all(&again.now()), expected);
    }

    #[test]
    fn a_change_the_file_refuses_does_not_hold_the_others_back() {
        let world = TestWorld::new("refused");
        let file = world.open();
        let kept = Kept::open(&file, prepare, &["things"]).unwrap();
        kept.record(|db| db.execute_batch("INSERT INTO nowhere VALUES (1)"))
            .unwrap();
        put(&kept, "a", 1).unwrap();
        file.flush();
        assert_eq!(all(&file.direct().unwrap()), [("a".to_owned(), 1)]);
    }

    #[test]
    fn a_change_refused_in_memory_never_reaches_the_file() {
        let world = TestWorld::new("never");
        let file = world.open();
        let kept = Kept::open(&file, prepare, &["things"]).unwrap();
        let refused = kept.change(|db| db.execute("INSERT INTO things VALUES ('a')", []));
        assert!(refused.is_err());
        file.flush();
        assert!(all(&file.direct().unwrap()).is_empty());
    }
}
