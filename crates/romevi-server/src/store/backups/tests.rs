// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::store::accounts::Store;
use crate::store::database::Options;
use rusqlite::Connection;
use std::{path::PathBuf, sync::Arc};

/// A server's folder of a test's own, removed when dropped.
pub(super) struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    pub(super) fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-backups-{}", u64::from_le_bytes(random));
        let folder = Self(std::env::temp_dir().join(name));
        std::fs::create_dir_all(folder.places().files.join("garage/deep")).unwrap();
        folder
    }

    pub(super) fn places(&self) -> Places {
        let db = self.0.join("db");
        Places {
            profiles: db.join("profiles.redb"),
            world: db.join("world.sqlite"),
            scripts: db.join("framework.sqlite"),
            files: db.join(FILES_FOLDER),
        }
    }

    fn backups(&self) -> Arc<Backups> {
        self.backups_of(Options::sqlite(&self.places().scripts))
    }

    /// The same with the resources' tables in `database`.
    pub(super) fn backups_of(&self, database: Options) -> Arc<Backups> {
        let places = self.places();
        let live = Live::stopped(&places);
        Backups::new(self.0.join("backups"), places, database, live)
    }

    fn scripts(&self) -> Connection {
        let db = Connection::open(self.places().scripts).unwrap();
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
            .unwrap();
        db.execute_batch("CREATE TABLE IF NOT EXISTS cars (plate TEXT)")
            .unwrap();
        db
    }

    fn add_car(&self) {
        self.scripts()
            .execute("INSERT INTO cars VALUES ('A')", [])
            .unwrap();
    }

    fn cars(&self) -> i64 {
        let count = "SELECT COUNT(*) FROM cars";
        self.scripts()
            .query_row(count, [], |row| row.get(0))
            .unwrap()
    }

    pub(super) fn sign_in(&self, account: &str) {
        let store = Store::open(&self.places().profiles, Default::default()).unwrap();
        store.sign_in(account, account, 1).unwrap();
    }

    pub(super) fn profiles(&self) -> usize {
        let store = Store::open(&self.places().profiles, Default::default()).unwrap();
        store.profiles().unwrap().len()
    }
}

#[test]
fn a_backup_holds_everything_and_restoring_it_brings_that_back() {
    let folder = Folder::new();
    let note = folder.places().files.join("garage/deep/note.txt");
    folder.add_car();
    folder.sign_in("one");
    std::fs::write(&note, "first").unwrap();
    let backups = folder.backups();
    let made = backups
        .make_now(Kind::Manual, " before the event ")
        .unwrap();
    assert_eq!((made.tables, made.rows), (1, 1));
    assert_eq!(made.note, "before the event");
    assert_eq!(backups.list().unwrap(), std::slice::from_ref(&made));
    assert_eq!(backups.check(&made.name).unwrap(), made);

    folder.add_car();
    folder.sign_in("two");
    std::fs::write(&note, "second").unwrap();
    std::fs::write(folder.places().files.join("new.txt"), "x").unwrap();
    // The way a running server does it: noted now, done by the next start.
    backups.restore_at_next_start(&made.name).unwrap();
    assert_eq!(folder.cars(), 2);
    let next = folder.backups();
    assert_eq!(next.state().restore.as_deref(), Some(made.name.as_str()));
    restore_noted(&next).unwrap();
    assert_eq!((folder.cars(), folder.profiles()), (1, 1));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "first");
    assert!(!folder.places().files.join("new.txt").exists());
    assert!(next.state().restore.is_none());
    assert!(folder.backups().state().restore.is_none());

    // What was there before is a backup too.
    let list = next.list().unwrap();
    let before = list.iter().find(|b| b.kind == Kind::BeforeRestore).unwrap();
    restore_now(&next, &before.name).unwrap();
    assert_eq!((folder.cars(), folder.profiles()), (2, 2));
}

#[test]
fn a_backup_is_made_of_a_server_that_runs_and_none_while_its_files_are_in_use() {
    let folder = Folder::new();
    folder.sign_in("one");
    let store = Arc::new(Store::open(&folder.places().profiles, Default::default()).unwrap());
    store.sign_in("two", "two", 2).unwrap();
    assert!(folder.backups().make_now(Kind::Manual, "").is_err());

    let places = folder.places();
    let theirs = Arc::clone(&store);
    let live = Live {
        profiles: Box::new(move || Ok(theirs.snapshot())),
        flush_world: Box::new(|| {}),
    };
    let database = Options::sqlite(&places.scripts);
    let running = Backups::new(folder.0.join("backups"), places, database, live);
    let made = running.make_now(Kind::Manual, "").unwrap();
    drop((running, store));
    folder.sign_in("three");
    restore_now(&folder.backups(), &made.name).unwrap();
    assert_eq!(folder.profiles(), 2);
}

#[test]
fn a_damaged_backup_is_not_restored_and_changes_nothing() {
    let folder = Folder::new();
    folder.add_car();
    // The first entry, long enough to be hit.
    folder.sign_in("one");
    let backups = folder.backups();
    let made = backups.make_now(Kind::Manual, "").unwrap();
    let path = backups.path(&made.name).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    /// Inside the first entry's data, after its name.
    const PLACE: usize = 200;
    bytes[PLACE] ^= 0xff;
    std::fs::write(&path, bytes).unwrap();
    folder.add_car();
    assert!(backups.check(&made.name).is_err());
    assert!(restore_now(&backups, &made.name).is_err());
    assert!(backups.state().restore.is_none());
    assert_eq!(folder.cars(), 2);
}

#[test]
fn only_the_newest_scheduled_ones_stay_and_all_that_were_asked_for() {
    let folder = Folder::new();
    folder.add_car();
    let backups = folder.backups();
    backups.set_keep(2);
    for _ in 0..3 {
        backups.make_now(Kind::Manual, "").unwrap();
        backups.make_now(Kind::Scheduled, "").unwrap();
    }
    let list = backups.list().unwrap();
    let count = |kind| list.iter().filter(|backup| backup.kind == kind).count();
    assert_eq!((count(Kind::Manual), count(Kind::Scheduled)), (3, 2));
}

fn until(what: &str, holds: impl Fn() -> bool) {
    const GIVE_UP: std::time::Duration = std::time::Duration::from_secs(60);
    let began = std::time::Instant::now();
    while !holds() {
        assert!(began.elapsed() < GIVE_UP, "never came: {what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_backup_is_checked_and_noted_while_nobody_waits() {
    let folder = Folder::new();
    folder.add_car();
    let backups = folder.backups();
    let made = backups.make_now(Kind::Manual, "").unwrap();
    assert!(backups.start_check("nobody").is_err());
    backups.start_check(&made.name).unwrap();
    until("the check", || backups.state().reading.is_none());
    assert!(backups.state().restore.is_none());
    backups.start_restore(&made.name).unwrap();
    until("the note", || backups.state().restore.is_some());
    until("the end", || backups.state().reading.is_none());
    assert_eq!(folder.backups().state().restore, Some(made.name));
    assert!(backups.cancel_restore().unwrap());

    // Taken back while it is read: it is not noted at the end.
    backups.now().reading = Some(Reading {
        name: "a".into(),
        restore: true,
    });
    assert!(
        backups
            .start_check(&backups.list().unwrap()[0].name)
            .is_err()
    );
    assert!(backups.cancel_restore().unwrap());
    assert!(!backups.state().reading.unwrap().restore);
}

#[test]
fn a_note_is_one_short_line() {
    let folder = Folder::new();
    let backups = folder.backups();
    let note = format!("a\x1b[2J\nb{}", "é".repeat(500));
    let made = backups.make_now(Kind::Manual, &note).unwrap();
    assert!(made.note.starts_with("a [2J bé"), "{}", made.note);
    assert!(made.note.len() <= 200);
}

#[test]
fn no_backup_is_made_or_restored_where_there_is_no_room() {
    let folder = Folder::new();
    folder.add_car();
    let backups = folder.backups();
    let made = backups.make_now(Kind::Manual, "").unwrap();
    backups.set_reserve(u64::MAX);
    folder.add_car();
    for kind in [Kind::Manual, Kind::Scheduled] {
        let error = backups.make_now(kind, "").unwrap_err().to_string();
        assert!(error.contains("too little room"), "{error}");
    }
    assert!(restore_now(&backups, &made.name).is_err());
    assert_eq!((backups.list().unwrap().len(), folder.cars()), (1, 2));
}

/// What a start finds when the server died in the middle of restoring `name`.
fn died(folder: &Folder, name: &str, before: Option<&str>, tries: u32) {
    let note = serde_json::json!({ "name": name, "before": before, "tries": tries });
    let path = folder.places().profiles.with_file_name("restore.json");
    std::fs::write(path, note.to_string()).unwrap();
}

#[test]
fn a_restore_the_server_dies_in_is_begun_again_and_given_up_after_a_few() {
    let folder = Folder::new();
    let count = || folder.backups().list().unwrap().len();
    folder.add_car();
    let wanted = folder.backups().make_now(Kind::Manual, "").unwrap().name;
    folder.add_car();
    folder.add_car();
    let before = folder.backups().make_now(Kind::BeforeRestore, "").unwrap();
    // What it left is in parts.
    folder.scripts().execute("DELETE FROM cars", []).unwrap();
    died(&folder, &wanted, Some(&before.name), 1);
    restore_noted(&folder.backups()).unwrap();
    assert_eq!((folder.cars(), count()), (1, 2), "no copy of the parts");
    assert!(folder.backups().state().restore.is_none());

    folder.scripts().execute("DELETE FROM cars", []).unwrap();
    died(&folder, &wanted, Some(&before.name), 3);
    restore_noted(&folder.backups()).unwrap();
    assert_eq!(folder.cars(), 3, "as it was before the restore");
    assert!(folder.backups().state().restore.is_none());

    // It never got as far as the copy, so nothing was changed.
    folder.add_car();
    died(&folder, &wanted, None, 3);
    restore_noted(&folder.backups()).unwrap();
    assert_eq!((folder.cars(), count()), (4, 2));
    assert!(folder.backups().state().restore.is_none());

    // One that fails after it was cut off goes back too.
    died(&folder, "gone", Some(&before.name), 1);
    restore_noted(&folder.backups()).unwrap();
    assert_eq!(folder.cars(), 3);
}

#[test]
fn a_second_server_on_the_same_files_leaves_the_restore_to_the_first_ones_next_start() {
    let folder = Folder::new();
    folder.sign_in("one");
    let made = folder.backups().make_now(Kind::Manual, "").unwrap();
    folder.backups().restore_at_next_start(&made.name).unwrap();
    let running = Store::open(&folder.places().profiles, Default::default()).unwrap();
    assert!(restore_noted(&folder.backups()).is_err());
    assert_eq!(folder.backups().state().restore, Some(made.name));
    drop(running);
    restore_noted(&folder.backups()).unwrap();
    assert!(folder.backups().state().restore.is_none());
}

#[test]
fn damaged_data_is_kept_aside_and_does_not_stop_a_restore() {
    let folder = Folder::new();
    folder.add_car();
    folder.sign_in("one");
    let backups = folder.backups();
    let made = backups.make_now(Kind::Manual, "").unwrap();
    let places = folder.places();
    for file in [&places.profiles, &places.scripts] {
        std::fs::write(file, [7; 5000]).unwrap();
    }
    assert!(backups.make_now(Kind::Manual, "").is_err());
    restore_now(&backups, &made.name).unwrap();
    assert_eq!((folder.cars(), folder.profiles()), (1, 1));
    let list = backups.list().unwrap();
    let before = list.iter().find(|b| b.kind == Kind::BeforeRestore).unwrap();
    assert_eq!(before.left_out.len(), 2, "{:?}", before.left_out);
    let mut kept = backups.opened(&before.name).unwrap();
    let kept = kept.read("damaged/framework.sqlite").unwrap();
    assert_eq!(kept, [7; 5000]);
}

#[test]
fn a_name_never_leads_out_of_the_folder() {
    let folder = Folder::new();
    let backups = folder.backups();
    for name in ["", "../db/world", "a/b", "a\\b", "C:a", ".", "nobody"] {
        assert!(backups.path(name).is_err(), "{name}");
        assert!(backups.remove(name).is_err(), "{name}");
    }
}

#[test]
fn what_a_stopped_backup_left_is_removed_and_nothing_else() {
    let folder = Folder::new();
    let place = folder.0.join("backups");
    std::fs::create_dir_all(place.join("2026-01-01_scheduled.copies")).unwrap();
    std::fs::write(place.join("2026-01-01_scheduled.part"), "").unwrap();
    std::fs::write(place.join("my notes.part"), "").unwrap();
    folder.backups();
    let left: Vec<_> = std::fs::read_dir(&place).unwrap().flatten().collect();
    assert_eq!(left.len(), 1);
}

#[test]
fn sizes_are_said_for_people() {
    assert_eq!(size(12), "12 bytes");
    assert_eq!(size(1536), "1.5 KiB");
    assert_eq!(size(5 << 30), "5.0 GiB");
}
