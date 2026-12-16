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
        let db = db.lock().unwrap();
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
        "script 'server.lua'",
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
        "script 'server.lua'",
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
        "script 'server.lua'",
        "assert(Storage.Get('greeting') == 'hello')",
    );
    let bundles = crate::resources::catalog::load_selected(&fixture.0, &["a".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}
