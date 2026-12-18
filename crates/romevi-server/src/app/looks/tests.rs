// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks store and the console's `look_clear`, against real databases.
use super::{Store, command};
use romevi_session::Look;
use rusqlite::{Connection, params};
use std::path::PathBuf;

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
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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
    Store::open(&folder.world())
        .unwrap()
        .save("acc1", &look)
        .unwrap();
    assert_eq!(
        Store::open(&folder.world()).unwrap().load("acc1"),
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

#[test]
fn a_damaged_row_is_no_look() {
    let folder = Folder::new();
    let store = Store::open(&folder.world()).unwrap();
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
    assert!(run("").unwrap_err().contains("look_clear"));
    assert!(run("x").unwrap_err().contains("look_clear"));
    assert!(run("1 2").unwrap_err().contains("look_clear"));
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
