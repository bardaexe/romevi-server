// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Moves to a real server (see `database/real_tests.rs`).

use super::*;
use crate::store::{database::real_tests::Real, world_file::TestWorld};

const TABLES: &str = "
CREATE TABLE players (id INTEGER PRIMARY KEY, license TEXT NOT NULL UNIQUE, cash INT DEFAULT 5,
    skin BLOB, joined TEXT DEFAULT CURRENT_TIMESTAMP, height REAL, CHECK (cash >= 0));
CREATE TABLE items (owner INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    slot INTEGER, weight, note TEXT DEFAULT 'it''s', PRIMARY KEY (owner, slot));
CREATE INDEX by_weight ON items (weight);
CREATE TABLE empty_one (a TEXT, b INTEGER);
CREATE TABLE resource_kvp (resource TEXT, key TEXT, value TEXT);
WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 999)
    INSERT INTO players (id, license, cash, skin, height)
    SELECT i, 'license:' || i || ' é🌴\\ \"', i * 7, CASE i % 3 WHEN 0 THEN NULL WHEN 1 THEN x'00ff5c78' ELSE x'6162' END, i / 7.0 FROM n;
INSERT INTO items (owner, slot, weight) VALUES (7, 1, 2), (7, 2, 2.5), (8, 1, NULL);
";

fn source(more: &str) -> TestWorld {
    let file = TestWorld::new("real-move");
    let db = Connection::open(&file.0).unwrap();
    db.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    db.execute_batch(TABLES).unwrap();
    db.execute_batch(more).unwrap();
    file
}

fn to(real: &Real, file: &TestWorld) -> Options {
    Options {
        file: file.0.clone(),
        ..real.options.clone()
    }
}

#[test]
fn tables_arrive_whole_on_a_real_server_and_go_on_counting() {
    let Some(real) = Real::new() else { return };
    let file = source("");
    let options = to(&real, &file);
    let moved = move_tables(&options, &mut |step| println!("{step}")).unwrap();
    let sizes: Vec<_> = moved
        .tables
        .iter()
        .map(|(name, rows)| (name.as_str(), *rows))
        .collect();
    assert_eq!(sizes, [("empty_one", 0), ("items", 3), ("players", 1000)]);
    assert!(moved.left_out[0].contains("CHECK"), "{:?}", moved.left_out);

    let mut there = real.beside();
    let count = |there: &mut Bulk, table: &str| {
        let rows = there.texts(&format!("SELECT CAST(COUNT(*) AS CHAR(9)) FROM {table}"));
        rows.unwrap()[0][0].trim().to_owned()
    };
    // The next id, the defaults, the ties and the unique texts work as in the file.
    there
        .execute("INSERT INTO players (license) VALUES ('new')")
        .unwrap();
    let new = "SELECT CAST(id AS CHAR(9)), CAST(cash AS CHAR(9)), joined FROM players WHERE license = 'new'";
    let new = there.texts(new).unwrap().remove(0);
    assert_eq!((new[0].trim(), new[1].trim()), ("1000", "5"));
    assert_eq!(new[2].len(), "2026-12-31 23:59:59".len());
    let twice = there.execute("INSERT INTO players (license) VALUES ('new')");
    assert!(twice.is_err());
    let orphan = there.execute("INSERT INTO items (owner, slot) VALUES (5000, 1)");
    assert!(orphan.is_err());
    there.execute("DELETE FROM players WHERE id = 7").unwrap();
    assert_eq!(count(&mut there, "items"), "1");

    // A second move finds the names taken, and touches nothing.
    let error = move_tables(&options, &mut |_| {}).unwrap_err().to_string();
    assert!(
        error.contains("players") && error.contains("already"),
        "{error}"
    );
    assert_eq!(count(&mut there, "players"), "1000");
}

#[test]
fn a_move_that_fails_on_a_real_server_leaves_nothing_there() {
    let Some(real) = Real::new() else { return };
    // An item of nobody: the tie to the players cannot be made once the rows are there.
    let file = source("INSERT INTO items (owner, slot) VALUES (4242, 1)");
    let error = move_tables(&to(&real, &file), &mut |_| {}).unwrap_err();
    println!("{error:#}");
    assert!(format!("{error:#}").contains("nothing was moved"));
    let mut there = real.beside();
    let left = "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_NAME IN ('players', 'items', 'empty_one') AND TABLE_SCHEMA";
    let here = match real.is_mysql() {
        true => "= DATABASE()",
        false => "= current_schema()",
    };
    let left = match real.is_mysql() {
        true => left.to_owned(),
        false => left.replace("SELECT TABLE_NAME", "SELECT TABLE_NAME::text"),
    };
    assert!(there.texts(&format!("{left} {here}")).unwrap().is_empty());
    let db = Connection::open(&file.0).unwrap();
    let rows: i64 = db
        .query_row("SELECT COUNT(*) FROM players", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1000);
}
