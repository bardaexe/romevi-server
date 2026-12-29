// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Storage` and `Database` from scripts: parameters, each resource's own keys, the sandbox.

use crate::resources::api::storage;
use crate::resources::tests::Fixture;
use romevi_script::Runtime;

#[test]
fn sqlite_parameters_kvp_isolation_and_sandbox_restrictions() {
    let fixture = Fixture::new();
    let database = fixture.0.join("framework.sqlite");
    {
        let db = storage::open(&database).unwrap();
        let db = db.kept.lock().unwrap();
        assert!(
            db.execute("ATTACH DATABASE 'other.sqlite' AS other", [])
                .is_err()
        );
        assert!(
            db.execute("ATTACH DATABASE ?1 AS other", ["other.sqlite"])
                .is_err()
        );
    }
    fixture.resource(
        "a",
        "scripts = ['server.lua']",
        r#"
        assert(Database.Scalar("SELECT value FROM resource_kvp WHERE resource = 'a' AND key = 'missing'") == nil)
        Storage.Set('greeting', 'hello')
        assert(Storage.Get('greeting') == 'hello')
        Database.Execute('CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL)')
        local id = Database.Insert('INSERT INTO notes (text) VALUES (?)', { "it's; DROP TABLE notes; --" })
        assert(Database.Scalar('SELECT text FROM notes WHERE id = ?', { id }) == "it's; DROP TABLE notes; --")
        assert(not pcall(Database.Query, "ATTACH DATABASE 'other.sqlite' AS other"))
        assert(not pcall(Database.Execute, 'PRAGMA journal_mode = DELETE'))
        assert(not pcall(Database.Transaction, {
            { sql = "INSERT INTO notes (text) VALUES ('kept?')" },
            { sql = 'INSERT INTO nowhere VALUES (1)' },
        }))
        assert(Database.Scalar('SELECT count(*) FROM notes') == 1)
        "#,
    );
    fixture.resource(
        "b",
        "scripts = ['server.lua']",
        "assert(Storage.Get('greeting') == nil)",
    );
    let host = fixture.host(&["a", "b"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    drop(host);

    // Only the storage primitives, no server: what `a` saved is still there.
    let mut runtime = Runtime::new();
    storage::install(&mut runtime, storage::open(&database).unwrap(), None);
    fixture.resource(
        "a",
        "scripts = ['server.lua']",
        "assert(Storage.Get('greeting') == 'hello')",
    );
    let bundles = crate::resources::catalog::load_selected(&fixture.0, &["a".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

/// A nil as the last value is a value: Lua keeps no nil at a list's end, so the `?`s after the
/// last value are `NULL`, in every call that takes values. A `table.pack` list counts its own.
#[test]
fn a_trailing_nil_is_a_null_value_in_every_call() {
    let fixture = Fixture::new();
    fixture.resource(
        "a",
        "scripts = ['server.lua']",
        r#"
        Database.Execute('CREATE TABLE trail (a TEXT NOT NULL, b TEXT)')
        local nothing = nil
        local id = Database.Insert('INSERT INTO trail (a, b) VALUES (?, ?)', { 'insert', nothing })
        assert(Database.Scalar('SELECT a FROM trail WHERE rowid = ? AND b IS NULL', { id }) == 'insert')
        assert(Database.Execute('INSERT INTO trail (a, b) VALUES (?, ?)', { 'execute', nothing }) == 1)
        Database.Transaction({
            { sql = 'INSERT INTO trail (a, b) VALUES (?, ?)', params = { 'transaction', nothing } },
        })
        Database.Insert('INSERT INTO trail (a, b) VALUES (?, ?)', table.pack('packed', nothing))
        assert(Database.Scalar('SELECT count(*) FROM trail WHERE b IS ?', { nothing }) == 4)
        local rows = Database.Query('SELECT a FROM trail WHERE a = ? AND b IS ?', { 'packed', nothing })
        assert(#rows == 1 and rows[1].a == 'packed')
        -- More values than `?`s still raise, and so does a count below the values given.
        assert(not pcall(Database.Execute, 'INSERT INTO trail (a) VALUES (?)', { 'a', 'b' }))
        assert(not pcall(Database.Execute, 'INSERT INTO trail (a) VALUES (?)', { 'a', 'b', n = 1 }))
        assert(not pcall(Database.Execute, 'INSERT INTO trail (a) VALUES (?)', { 'a', n = 'one' }))
        -- So do too few when the call says how many there are: none, or a count.
        assert(not pcall(Database.Query, 'SELECT ?'))
        assert(not pcall(Database.Query, 'SELECT ?, ?', { 'a', n = 1 }))
        assert(not pcall(Database.Transaction, { { sql = "INSERT INTO trail (a) VALUES ('x' || ?)" } }))
        "#,
    );
    let host = fixture.host(&["a"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// A resource asks whether a table is there and what its columns are; pragmas stay refused.
#[test]
fn a_tables_columns_are_read_without_a_pragma() {
    let fixture = Fixture::new();
    fixture.resource(
        "a",
        "scripts = ['server.lua']",
        r#"
        Database.Execute('CREATE TABLE shape (id INTEGER PRIMARY KEY, name TEXT NOT NULL, note)')
        assert(Database.HasTable('shape') and Database.HasTable('SHAPE'))
        assert(not Database.HasTable('nowhere'))
        local columns = Database.Columns('shape')
        assert(#columns == 3, #columns)
        assert(columns[1].name == 'id' and columns[1].type == 'INTEGER' and columns[1].primaryKey)
        assert(columns[2].name == 'name' and columns[2].type == 'TEXT' and columns[2].notNull)
        assert(not columns[2].primaryKey)
        assert(columns[3].name == 'note' and columns[3].type == nil and not columns[3].notNull)
        assert(Database.Columns('nowhere') == nil)
        Database.Execute('CREATE TABLE "odd ""name""" (x)')
        assert(Database.Columns('odd "name"')[1].name == 'x')
        Database.Execute('CREATE VIEW shape_names AS SELECT name FROM shape')
        assert(not Database.HasTable('shape_names'))
        assert(not pcall(Database.HasTable, 42))
        assert(not pcall(Database.Columns, ''))
        assert(not pcall(Database.Query, 'PRAGMA table_info(shape)'))
        assert(not pcall(Database.Query, "SELECT * FROM pragma_table_info('shape')"))
        "#,
    );
    let host = fixture.host(&["a"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}
