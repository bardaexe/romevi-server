// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks store and the console's `skin_clear`, against real databases.
use super::{Store, command};
use crate::store::world_file::WorldFile;
use romevi_session::Look;
use rusqlite::{Connection, params};
use std::path::PathBuf;
use std::sync::Arc;

/// A street people's body model, past the signed 64-bit range, and two of its pieces.
const BODY: u64 = 0xF696_E2E6_6386_F821;
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "romevi-looks-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn world(&self) -> PathBuf {
        self.0.join("world.sqlite")
    }

    fn file(&self) -> Arc<WorldFile> {
        WorldFile::open(&self.world()).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_height_is_kept_and_one_no_look_has_makes_the_row_damaged() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let tall = Look::new(BODY, vec![HEAD]).with_height(192);
    store.save("acc1", &tall).unwrap();
    assert_eq!(store.load("acc1"), Ok(Some(tall)));
    store.save("acc1", &Look::new(BODY, vec![HEAD])).unwrap();
    assert_eq!(store.load("acc1").unwrap().unwrap().height, 0);
    drop(store);
    let db = Connection::open(folder.world()).unwrap();
    for wrong in [-1i64, 100, 70_000] {
        db.execute("UPDATE looks SET height = ?1", params![wrong])
            .unwrap();
        let store = Store::open(&folder.file()).unwrap();
        assert_eq!(store.load("acc1"), Ok(None), "{wrong} centimetres");
    }
}

#[test]
fn a_look_is_kept_replaced_and_cleared_per_account() {
    let store = Store::memory().unwrap();
    assert_eq!(store.load("acc1"), Ok(None));
    let look = Look::new(BODY, vec![HEAD, EYES]);
    store.save("acc1", &look).unwrap();
    assert_eq!(store.load("acc1"), Ok(Some(look)));
    assert_eq!(store.load("acc2"), Ok(None));
    let other = Look::new(BODY, vec![EYES]);
    store.save("acc1", &other).unwrap();
    assert_eq!(store.load("acc1"), Ok(Some(other.clone())));
    store.save("acc2", &other).unwrap();
    assert_eq!(store.clear("acc1"), Ok(true));
    assert_eq!(store.clear("acc1"), Ok(false));
    assert_eq!(store.load("acc1"), Ok(None));
    assert_eq!(store.clear_all(), Ok(1));
    assert_eq!(store.load("acc2"), Ok(None));
}

#[test]
fn a_kept_look_outlives_the_store_and_its_pieces_are_four_bytes_each() {
    let folder = Folder::new();
    let look = Look::new(BODY, vec![HEAD, EYES]);
    Store::open(&folder.file())
        .unwrap()
        .save("acc1", &look)
        .unwrap();
    assert_eq!(
        Store::open(&folder.file()).unwrap().load("acc1"),
        Ok(Some(look))
    );
    let db = Connection::open(folder.world()).unwrap();
    let (model, pieces): (i64, Vec<u8>) = db
        .query_row(
            "SELECT model, pieces FROM looks WHERE account = 'acc1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(model as u64, BODY);
    let mut expected = HEAD.to_le_bytes().to_vec();
    expected.extend_from_slice(&EYES.to_le_bytes());
    assert_eq!(pieces, expected);
}

/// A colour key of a piece.
const COLOUR: u32 = 0x55AA_1234;

#[test]
fn a_look_s_colours_are_kept_with_it() {
    let folder = Folder::new();
    let look = Look::with_variants(BODY, vec![HEAD, EYES], vec![(EYES, COLOUR)]);
    let store = Store::open(&folder.file()).unwrap();
    store.save("acc1", &look).unwrap();
    assert_eq!(store.load("acc1"), Ok(Some(look)));
    let plain = Look::new(BODY, vec![HEAD]);
    store.save("acc1", &plain).unwrap();
    assert_eq!(store.load("acc1"), Ok(Some(plain)));
    drop(store);
    let db = Connection::open(folder.world()).unwrap();
    let variants: Option<Vec<u8>> = db
        .query_row(
            "SELECT variants FROM looks WHERE account = 'acc1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(variants, None);
}

#[test]
fn a_database_from_before_colours_is_read_and_kept_in() {
    let folder = Folder::new();
    {
        let db = Connection::open(folder.world()).unwrap();
        db.execute_batch(
            "CREATE TABLE looks (
                 account TEXT PRIMARY KEY NOT NULL,
                 model INTEGER NOT NULL,
                 pieces BLOB NOT NULL,
                 updated INTEGER NOT NULL
             ) STRICT;",
        )
        .unwrap();
        db.execute(
            "INSERT INTO looks (account, model, pieces, updated) VALUES ('acc1', ?1, ?2, 0)",
            params![BODY as i64, HEAD.to_le_bytes().to_vec()],
        )
        .unwrap();
    }
    let store = Store::open(&folder.file()).unwrap();
    assert_eq!(store.load("acc1"), Ok(Some(Look::new(BODY, vec![HEAD]))));
    let look = Look::with_variants(BODY, vec![HEAD], vec![(HEAD, COLOUR)]);
    store.save("acc2", &look).unwrap();
    drop(store);
    assert_eq!(
        Store::open(&folder.file()).unwrap().load("acc2"),
        Ok(Some(look))
    );
}

#[test]
fn a_damaged_row_is_no_look() {
    let folder = Folder::new();
    drop(Store::open(&folder.file()).unwrap());
    let db = Connection::open(folder.world()).unwrap();
    let rows: [(&str, i64, Vec<u8>); 4] = [
        // Not whole pieces.
        ("half", BODY as i64, vec![1, 2, 3]),
        // No model.
        ("bodiless", 0, HEAD.to_le_bytes().to_vec()),
        // A piece 0.
        ("zero", BODY as i64, vec![0; 4]),
        // A piece twice.
        (
            "twice",
            BODY as i64,
            [HEAD.to_le_bytes(), HEAD.to_le_bytes()].concat(),
        ),
    ];
    for (account, model, pieces) in rows {
        db.execute(
            "INSERT INTO looks (account, model, pieces, updated) VALUES (?1, ?2, ?3, 0)",
            params![account, model, pieces],
        )
        .unwrap();
        let store = Store::open(&folder.file()).unwrap();
        assert_eq!(store.load(account), Ok(None), "{account}");
    }
    let colours: [(&str, Vec<u8>); 3] = [
        // Not a whole colour.
        ("half colour", vec![1, 2, 3, 4, 5]),
        // A colour of a piece not in the look.
        (
            "stray colour",
            [EYES.to_le_bytes(), COLOUR.to_le_bytes()].concat(),
        ),
        // A colour 0.
        ("zero colour", [HEAD.to_le_bytes(), [0; 4]].concat()),
    ];
    for (account, variants) in colours {
        db.execute(
            "INSERT INTO looks (account, model, pieces, variants, updated)
             VALUES (?1, ?2, ?3, ?4, 0)",
            params![account, BODY as i64, HEAD.to_le_bytes().to_vec(), variants],
        )
        .unwrap();
        let store = Store::open(&folder.file()).unwrap();
        assert_eq!(store.load(account), Ok(None), "{account}");
    }
}

/// A server with a world file and one signed-in player in its lobby: their id.
fn server_with_player(folder: &Folder, account: Option<&str>) -> (crate::Server, u64) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_world(&folder.world(), None).unwrap();
    let (member, _) = server
        .shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    drop(member);
    {
        let mut lobby = server.shared.lobby.lock().unwrap();
        let seat = lobby.seats.get_mut(&id).unwrap();
        seat.left = None;
        seat.account = account.map(str::to_owned);
    }
    (server, id.get())
}

#[test]
fn the_console_clears_a_player_s_kept_look_or_every_one() {
    let folder = Folder::new();
    let (server, id) = server_with_player(&folder, Some("acc1"));
    let shared = &server.shared;
    let run = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        command(shared, &words)
    };
    let look = Look::new(BODY, vec![HEAD]);
    shared.looks().save("acc1", &look).unwrap();
    shared.looks().save("acc2", &look).unwrap();
    assert!(run("").unwrap_err().contains("skin_clear"));
    assert!(run("x").unwrap_err().contains("skin_clear"));
    assert!(run("1 2").unwrap_err().contains("skin_clear"));
    assert!(run("999").unwrap_err().contains("no player 999"));
    assert!(
        run(&id.to_string())
            .unwrap()
            .contains("kept look is removed")
    );
    assert_eq!(shared.looks().load("acc1"), Ok(None));
    assert!(run(&id.to_string()).unwrap().contains("has no kept look"));
    assert!(run("ALL").unwrap().starts_with("1 kept look(s) removed"));
    assert_eq!(shared.looks().load("acc2"), Ok(None));
}

#[test]
fn a_player_without_an_account_has_no_kept_look() {
    let folder = Folder::new();
    let (server, id) = server_with_player(&folder, None);
    let words = [id.to_string()];
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    assert!(
        command(&server.shared, &words)
            .unwrap_err()
            .contains("no portal account")
    );
}
