// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `db/framework.sqlite`: opened with its limits, for `Storage` and, with SQLite as the resources'
//! database, for `Database` (`super::database`).
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
};
use std::{
    path::Path,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

/// How long a database another connection writes to is waited for.
const BUSY: Duration = Duration::from_secs(2);
/// The largest string or blob a resource stores.
const MAX_LENGTH: i32 = 1_048_576;
/// The longest SQL of one statement.
const MAX_SQL: i32 = 65_536;
/// How often the write-ahead log is copied into the database.
const COPY_EVERY: Duration = Duration::from_secs(60);
/// How often the thread that copies looks whether the database is still open.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Opens (or makes) the file at `path` for `Storage`, shared.
///
/// A script's statement does not wait for the disk to confirm it: the change is with the
/// operating system when it returns, and on the disk with the next copy into the database, which
/// a thread of its own makes ([`copy_behind`]). A server that crashes loses nothing of it; a PC
/// that loses power may lose the changes since the last copy, and the database stays whole.
pub(crate) fn open(path: &Path) -> anyhow::Result<Arc<Mutex<Connection>>> {
    let db = connection(path)?;
    // The format existing databases have.
    db.execute(
        "CREATE TABLE IF NOT EXISTS resource_kvp (resource TEXT NOT NULL, key TEXT NOT NULL, \
         value TEXT NOT NULL, PRIMARY KEY(resource,key))",
        [],
    )?;
    let db = Arc::new(Mutex::new(db));
    let (path, held) = (path.to_owned(), Arc::downgrade(&db));
    std::thread::Builder::new()
        .name("romevi-storage".into())
        .spawn(move || copy_behind(&path, &held))?;
    Ok(db)
}

/// A connection to the file at `path` that scripts may use, with its limits.
pub(crate) fn connection(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(BUSY)?;
    // Answers with the mode it took.
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    // Answers with the number of pages it took.
    db.query_row("PRAGMA wal_autocheckpoint = 0", [], |_| Ok(()))?;
    db.pragma_update(None, "foreign_keys", true)?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_LENGTH)?;
    db.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_SQL)?;
    // Scripts reach no other file, no setting of the connection and no native code.
    db.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Pragma { .. }
        // A parameterised ATTACH comes without a file name, as an action the binding does not
        // know.
        | AuthAction::Unknown { .. } => Authorization::Deny,
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }))?;
    Ok(db)
}

/// Copies the write-ahead log into the database at `path` every [`COPY_EVERY`], on a connection
/// of its own that holds up no statement, for as long as the database is open.
fn copy_behind(path: &Path, held: &Weak<Mutex<Connection>>) {
    let mut copied = Instant::now();
    let mut failed = false;
    loop {
        std::thread::sleep(LOOK_EVERY);
        if held.strong_count() == 0 {
            return;
        }
        if copied.elapsed() < COPY_EVERY {
            continue;
        }
        copied = Instant::now();
        match copy(path) {
            Ok(()) => failed = false,
            Err(error) if !std::mem::replace(&mut failed, true) => warn!(
                "server",
                "the resources' database could not be brought up to date and is tried again: {error}"
            ),
            Err(_) => {}
        }
    }
}

/// Copies what it can of the write-ahead log into the database at `path`, waiting for nobody.
fn copy(path: &Path) -> rusqlite::Result<()> {
    let db = Connection::open(path)?;
    db.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::world_file::TestWorld;

    #[test]
    fn statements_wait_for_no_disk_and_the_copy_brings_the_database_up_to_date() {
        let file = TestWorld::new("scripts");
        let db = open(&file.0).unwrap();
        let held = db.lock().unwrap();
        let before = std::fs::metadata(&file.0).unwrap().len();
        held.execute("CREATE TABLE things (n INTEGER)", []).unwrap();
        held.execute("INSERT INTO things VALUES (7)", []).unwrap();
        assert_eq!(std::fs::metadata(&file.0).unwrap().len(), before);
        copy(&file.0).unwrap();
        assert!(std::fs::metadata(&file.0).unwrap().len() > before);
    }
}
