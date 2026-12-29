// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::store::{database::tables::Preset, world_file::TestWorld};

const TABLES: &str = "
CREATE TABLE Players (id INTEGER PRIMARY KEY, license TEXT NOT NULL UNIQUE, cash INT DEFAULT 5,
    skin BLOB, joined TEXT DEFAULT CURRENT_TIMESTAMP, CHECK (cash >= 0));
CREATE TABLE items (owner INTEGER NOT NULL REFERENCES Players(id) ON DELETE CASCADE,
    slot INTEGER, weight, PRIMARY KEY (owner, slot));
CREATE INDEX by_weight ON items (weight);
CREATE INDEX heavy ON items (weight) WHERE weight > 5;
CREATE VIEW rich AS SELECT * FROM Players;
CREATE TABLE resource_kvp (resource TEXT, key TEXT, value TEXT);
INSERT INTO Players (id, license, cash, skin) VALUES (7, 'abc', 1, x'00ff');
INSERT INTO items VALUES (7, 1, 2), (7, 2, 2.5);
";

fn read(kind: Kind) -> (Vec<Source>, Vec<String>) {
    let file = TestWorld::new("mover");
    let db = Connection::open(&file.0).unwrap();
    db.execute_batch(TABLES).unwrap();
    let mut left_out = Vec::new();
    let sources = sources(&db, kind, &mut left_out).unwrap();
    drop(db);
    (sources, left_out)
}

#[test]
fn a_column_is_what_its_values_are() {
    let (sources, left_out) = read(Kind::Mysql);
    let names: Vec<&str> = sources.iter().map(|s| s.table.name.as_str()).collect();
    assert_eq!(names, ["Players", "items"], "Storage's table stays");
    let players = &sources[0].table.columns;
    let holds: Vec<Holds> = players.iter().map(|column| column.holds).collect();
    let expected = [
        Holds::Id,
        Holds::Text,
        Holds::Integer,
        Holds::Bytes,
        Holds::Text,
    ];
    assert_eq!(holds, expected);
    assert_eq!(players[1].length, Some(255), "MySQL's keys need a length");
    assert_eq!(players[2].default, Some(Preset::Integer(5)));
    assert_eq!(players[4].default, Some(Preset::NowAsText));
    // One of its values has a fraction.
    assert_eq!(sources[1].table.columns[2].holds, Holds::Number);
    let said = left_out.join("; ");
    for part in [
        "CHECK rules of the table Players",
        "view rich",
        "index heavy",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}

#[test]
fn indexes_and_ties_come_after_the_rows() {
    let (sources, _) = read(Kind::Postgres);
    let items = sources.iter().find(|s| s.table.name == "items").unwrap();
    assert_eq!(
        items.after(Kind::Postgres),
        [
            "CREATE INDEX \"items_weight_idx\" ON \"items\" (\"weight\")",
            "ALTER TABLE \"items\" ADD FOREIGN KEY (\"owner\") REFERENCES \"players\" (\"id\") ON UPDATE NO ACTION ON DELETE CASCADE",
        ]
    );
    let players = sources.iter().find(|s| s.table.name == "players").unwrap();
    assert_eq!(
        players.select(),
        "SELECT \"id\", \"license\", \"cash\", \"skin\", \"joined\" FROM \"Players\""
    );
    let after = players.after(Kind::Postgres);
    assert!(after.iter().any(|sql| sql.contains("setval")), "{after:?}");
}

#[test]
fn a_row_sums_the_same_whichever_database_gives_it() {
    let (sources, _) = read(Kind::Mysql);
    let table = &sources[0].table;
    let sum = |rows: &[Vec<Cell>]| {
        let mut sum = Sum::default();
        for row in rows {
            sum.add(table, row).unwrap();
        }
        sum
    };
    let text = |text: &str| Cell::Text(text.into());
    let row = |id: i64, skin: Cell| vec![Cell::Integer(id), text("a"), Cell::Null, skin, text("")];
    let sent = sum(&[row(1, Cell::Bytes(vec![0x41])), row(2, Cell::Null)]);
    // The other order, and the bytes as MySQL gives those that are text.
    assert_eq!(sent, sum(&[row(2, Cell::Null), row(1, text("A"))]));
    // PostgreSQL's text of everything.
    let postgres = vec![text("1"), text("a"), Cell::Null, text("\\x41"), text("")];
    assert_eq!(sent, sum(&[postgres, row(2, Cell::Null)]));
    assert_ne!(sent, sum(&[row(1, Cell::Null), row(2, Cell::Null)]));
    assert_ne!(sent, sum(&[row(1, Cell::Bytes(vec![0x41]))]));
}

#[test]
fn a_move_needs_another_database_and_a_file() {
    let file = TestWorld::new("nowhere");
    let options = Options::sqlite(&file.0);
    let error = move_tables(&options, &mut |_| {}).unwrap_err().to_string();
    assert!(error.contains("still says SQLite"), "{error}");
}
