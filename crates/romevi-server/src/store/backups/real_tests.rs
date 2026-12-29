// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Backups with the tables on a real server (see `database/real_tests.rs`).

use super::{tests::Folder, *};
use crate::store::database::{Options, real_tests::Real};
use rusqlite::Connection;
use std::sync::Arc;

const MYSQL: &[&str] = &[
    "CREATE TABLE a_owners (id BIGINT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(40) UNIQUE, big BIGINT UNSIGNED, f FLOAT, d DOUBLE, dec_ DECIMAL(20, 4), raw BLOB, bits BIT(9), day DATE, at DATETIME(6), ts TIMESTAMP NULL, t TIME, j JSON, e ENUM('x', 'it''s'), twice BIGINT AS (d * 20) STORED, shown BIGINT AS (d * 30) VIRTUAL)",
    "CREATE TABLE b_cars (plate VARCHAR(16) PRIMARY KEY, owner BIGINT, FOREIGN KEY (owner) REFERENCES a_owners (id) ON DELETE CASCADE, KEY by_owner (owner))",
    "CREATE TABLE c_log (what TEXT)",
    "CREATE TRIGGER told AFTER DELETE ON b_cars FOR EACH ROW BEGIN INSERT INTO c_log VALUES (OLD.plate); END",
    "CREATE VIEW seen AS SELECT name FROM a_owners",
    "SET SESSION sql_mode = CONCAT(@@SESSION.sql_mode, ',NO_AUTO_VALUE_ON_ZERO')",
    "INSERT INTO a_owners (id, name, big, f, d, dec_, raw, bits, day, at, ts, t, j, e) VALUES (0, 'zero 🌴\\', 18446744073709551615, 0.1, 0.1, 1234567890.1234, x'00ff27', b'100000001', '2026-02-03', '2026-02-03 04:05:06.789', '2026-02-03 04:05:06', '-26:03:04', '{\"a\": 1}', 'it''s'), (41, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
];

const POSTGRES: &[&str] = &[
    "CREATE TYPE mood AS ENUM ('x', 'it''s')",
    "CREATE SEQUENCE tickets START 50",
    "CREATE TABLE a_owners (id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, name VARCHAR(40) UNIQUE, f REAL, d DOUBLE PRECISION, dec_ NUMERIC(20, 4), raw BYTEA, day DATE, at TIMESTAMP, ts TIMESTAMPTZ, j JSONB, e mood, many INTEGER[], twice BIGINT GENERATED ALWAYS AS (length(name) * 2) STORED, ticket BIGINT DEFAULT nextval('tickets'), CHECK (f < 5))",
    "CREATE TABLE b_cars (plate VARCHAR(16) PRIMARY KEY, number SERIAL, owner BIGINT REFERENCES a_owners (id) ON DELETE CASCADE)",
    "CREATE INDEX by_owner ON b_cars (owner) WHERE owner > 1",
    "CREATE TABLE c_log (what TEXT)",
    "CREATE FUNCTION tell() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN INSERT INTO c_log VALUES (OLD.plate); RETURN OLD; END $$",
    "CREATE TRIGGER told AFTER DELETE ON b_cars FOR EACH ROW EXECUTE FUNCTION tell()",
    "CREATE VIEW seen AS SELECT name FROM a_owners",
    "INSERT INTO a_owners (id, name, f, d, dec_, raw, day, at, ts, j, e, many) OVERRIDING SYSTEM VALUE VALUES (0, 'zero 🌴\\', 0.1, 0.1, 1234567890.1234, '\\x00ff27', '2026-02-03', '2026-02-03 04:05:06.789', '2026-02-03 04:05:06+00', '{\"a\": 1}', 'it''s', '{1,NULL,3}'), (41, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)",
    "SELECT setval(pg_get_serial_sequence('a_owners', 'id'), 41)",
];

const BOTH: &[&str] = &["INSERT INTO b_cars (plate, owner) VALUES ('A', 0), ('B', 41)"];

/// A server's folder whose resources' tables are on the real server, filled.
fn filled(real: &Real) -> (Folder, Arc<Backups>) {
    let mut there = real.beside();
    let own = if real.is_mysql() { MYSQL } else { POSTGRES };
    for sql in own.iter().chain(BOTH) {
        there.execute(sql).unwrap_or_else(|why| panic!("{why:#}"));
    }
    let folder = Folder::new();
    let options = Options {
        file: folder.places().scripts,
        ..real.options.clone()
    };
    let backups = folder.backups_of(options);
    (folder, backups)
}

/// Every row of every table, as text.
fn all(real: &Real) -> Vec<Vec<Vec<String>>> {
    let mut there = real.beside();
    let tables = ["a_owners", "b_cars", "c_log"];
    let rows = tables.map(|table| {
        let sql = match real.is_mysql() {
            true => format!("SELECT * FROM {table} ORDER BY 1"),
            false => format!("SELECT {table}::text FROM {table} ORDER BY 1"),
        };
        there.texts(&sql).unwrap()
    });
    rows.into()
}

fn change(real: &Real) {
    let mut there = real.beside();
    for sql in [
        "DELETE FROM b_cars WHERE plate = 'A'",
        "UPDATE a_owners SET name = 'other' WHERE id = 41",
        "INSERT INTO a_owners (name) VALUES ('later')",
    ] {
        there.execute(sql).unwrap();
    }
}

#[test]
fn a_real_database_is_backed_up_and_restored_whole() {
    let Some(real) = Real::new() else { return };
    let (folder, backups) = filled(&real);
    folder.sign_in("one");
    let before = all(&real);
    let made = backups.make_now(Kind::Manual, "").unwrap();
    println!("{made:?}");
    assert_eq!((made.tables, made.rows), (3, 4));
    assert_eq!(made.database, real.options.kind.word());
    let said = made.left_out.join("; ");
    let expected = if real.is_mysql() {
        "view seen"
    } else {
        "function tell"
    };
    assert!(said.contains(expected), "{said}");
    assert_eq!(backups.check(&made.name).unwrap(), made);

    change(&real);
    folder.sign_in("two");
    real.beside()
        .execute("CREATE TABLE d_new (n INTEGER)")
        .unwrap();
    let after = all(&real);
    assert_ne!(before, after);
    restore_now(&backups, &made.name).unwrap();
    assert_eq!(all(&real), before);
    assert_eq!(folder.profiles(), 1);

    // What was around the rows works again: counting, ties, triggers and views.
    let mut there = real.beside();
    there
        .execute("INSERT INTO a_owners (name) VALUES ('next')")
        .unwrap();
    let id = match real.is_mysql() {
        true => "SELECT id FROM a_owners WHERE name = 'next'",
        false => "SELECT id::text FROM a_owners WHERE name = 'next'",
    };
    assert_eq!(there.texts(id).unwrap(), [["42"]]);
    assert!(
        there
            .execute("INSERT INTO b_cars (plate, owner) VALUES ('C', 99)")
            .is_err()
    );
    there
        .execute("DELETE FROM b_cars WHERE plate = 'B'")
        .unwrap();
    assert_eq!(there.texts("SELECT what FROM c_log").unwrap(), [["B"]]);
    there.execute("SELECT * FROM seen").unwrap();
    there.execute("SELECT * FROM d_new").unwrap();
    drop(there);

    // And back to what was there before the restore.
    let list = backups.list().unwrap();
    let safety = list.iter().find(|b| b.kind == Kind::BeforeRestore).unwrap();
    restore_now(&backups, &safety.name).unwrap();
    assert_eq!(all(&real), after);
    assert_eq!(folder.profiles(), 2);
}

#[test]
fn a_restore_that_fails_in_a_real_database_leaves_it_as_it_was() {
    let Some(real) = Real::new() else { return };
    let (folder, backups) = filled(&real);
    folder.sign_in("one");
    let made = backups.make_now(Kind::Manual, "").unwrap();
    change(&real);
    folder.sign_in("two");
    // A view has the name of a table now: the restore gets as far as this one, after others.
    let mut there = real.beside();
    there.execute("DROP TABLE c_log").unwrap();
    there
        .execute("CREATE VIEW c_log AS SELECT 'mine' AS what")
        .unwrap();
    let before = all(&real);
    let error = restore_now(&backups, &made.name).unwrap_err();
    println!("{error:#}");
    assert!(!format!("{error:#}").contains("failed too"), "{error:#}");
    assert_eq!(all(&real), before);
    assert_eq!(folder.profiles(), 2);
    assert!(backups.state().restore.is_none());
}

/// Windows does not let go of a file that is open, which is how a file can be in the way there.
#[cfg(windows)]
#[test]
fn real_tables_are_put_back_when_the_files_cannot_be_replaced() {
    let Some(real) = Real::new() else { return };
    let (folder, _) = filled(&real);
    folder.sign_in("one");
    let world = Connection::open(folder.places().world).unwrap();
    world.execute_batch("CREATE TABLE w (n INTEGER)").unwrap();
    let options = Options {
        file: folder.places().scripts,
        ..real.options.clone()
    };
    let backups = folder.backups_of(options);
    let made = backups.make_now(Kind::Manual, "").unwrap();
    change(&real);
    folder.sign_in("two");
    let before = all(&real);
    let error = restore_now(&backups, &made.name).unwrap_err();
    println!("{error:#}");
    assert!(format!("{error:#}").contains("world.sqlite"), "{error:#}");
    assert_eq!(all(&real), before);
    assert_eq!(folder.profiles(), 2);
    drop(world);
    restore_now(&backups, &made.name).unwrap();
    assert_eq!(folder.profiles(), 1);
}
