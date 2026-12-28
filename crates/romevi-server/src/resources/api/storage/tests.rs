// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Storage` and `Database` as resources use them: real resources started in the test host,
//! ticked by hand.
use crate::resources::host::Host;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-storage-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn resource(&self, name: &str, script: &str) {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.toml"), "scripts = ['main.lua']").unwrap();
        std::fs::write(folder.join("main.lua"), script).unwrap();
    }

    fn database(&self) -> PathBuf {
        self.0.join("framework.sqlite")
    }

    fn host(&self, starts: &[&str]) -> Host {
        let host = Host::with_starts(
            self.0.clone(),
            self.database(),
            starts.iter().map(|s| (*s).into()).collect(),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        host
    }

    /// What resource `owner` keeps under `key`, as text.
    fn kept(&self, owner: &str, key: &str) -> Option<String> {
        use rusqlite::OptionalExtension;
        rusqlite::Connection::open(self.database())
            .unwrap()
            .query_row(
                "SELECT value FROM resource_kvp WHERE resource=?1 AND key=?2",
                [owner, key],
                |row| row.get(0),
            )
            .optional()
            .unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tick(host: &mut Host, ms: u64) {
    host.runtime
        .tick(Duration::from_millis(ms), Duration::from_millis(100));
}

fn clean(host: &Host) {
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
}

#[test]
fn storage_keeps_json_values_per_resource_across_restarts() {
    let folder = Folder::new();
    folder.resource(
        "keeper",
        r#"
        Storage.Set('text', 'hello')
        Storage.Set('whole', 42)
        Storage.Set('fraction', 2.5)
        Storage.Set('yes', true)
        Storage.Set('no', false)
        Storage.Set('table', { list = { 1, 2, 3 }, name = 'ana', nested = { deep = true } })
        Storage.Set('place', Vector3(1, 2, 3))
        Storage.Set('gone', 'soon')
        Storage.Set('gone', nil)
        Storage.Set('shared', 'keeper')
        assert(Storage.Get('text') == 'hello')
        assert(Storage.Get('whole') == 42 and math.type(Storage.Get('whole')) == 'integer')
        assert(Storage.Get('fraction') == 2.5)
        assert(Storage.Get('yes') == true and Storage.Get('no') == false)
        local t = Storage.Get('table')
        assert(#t.list == 3 and t.list[3] == 3 and t.name == 'ana' and t.nested.deep == true)
        local place = Storage.Get('place')
        assert(place.x == 1 and place.y == 2 and place.z == 3)
        assert(Storage.Get('gone') == nil and Storage.Get('never') == nil)

        -- Mistakes raise, naming the call and the argument.
        local function fails(pattern, fn, ...)
            local ok, why = pcall(fn, ...)
            assert(not ok, 'expected a failure: ' .. pattern)
            assert(tostring(why):find(pattern), tostring(why))
            assert(tostring(why):find('main.lua:%d+:'), 'at the script line: ' .. tostring(why))
        end
        fails('Storage.Set: argument 1 %(key%) is 1 to 128 bytes', Storage.Set, '', 1)
        fails('Storage.Set: argument 1 %(key%) is 1 to 128 bytes', Storage.Set, string.rep('k', 129), 1)
        fails('Storage.Set: argument 1 %(key%) must be a string', Storage.Set, 5, 1)
        fails('Storage.Get: argument 1 %(key%) must be a string', Storage.Get, nil)
        fails('Storage.Set: argument 2 %(value%) must be', Storage.Set, 'f', print)
        fails('cannot be stored: a Bucket is not JSON', Storage.Set, 'b', { Bucket.Get(1) })
        local loop = {} loop.self = loop
        fails('cannot be stored: a table that contains itself', Storage.Set, 'loop', loop)
        fails('at most 65536', Storage.Set, 'big', string.rep('x', 70000))
        -- A key of 128 bytes is fine.
        Storage.Set(string.rep('k', 128), 1)

        -- A value kept as plain text (written before values were JSON) reads as that text.
        assert(Storage.Get('plain') == 'not json')
        Storage.Set('done', true)
        "#,
    );
    folder.resource(
        "other",
        r#"
        assert(Storage.Get('text') == nil, 'each resource has its own keys')
        Storage.Set('shared', 'other')
        "#,
    );
    super::open(&folder.database())
        .unwrap()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO resource_kvp VALUES ('keeper', 'plain', 'not json')",
            [],
        )
        .unwrap();
    let mut host = folder.host(&["keeper", "other"]);
    clean(&host);
    assert_eq!(folder.kept("keeper", "done").as_deref(), Some("true"));
    assert_eq!(folder.kept("keeper", "text").as_deref(), Some("\"hello\""));
    assert_eq!(
        folder.kept("keeper", "shared").as_deref(),
        Some("\"keeper\"")
    );
    assert_eq!(folder.kept("other", "shared").as_deref(), Some("\"other\""));
    assert_eq!(folder.kept("keeper", "gone"), None);
    host.stop_all();

    // Started again, it finds what it kept.
    folder.resource(
        "keeper",
        r#"
        assert(Storage.Get('whole') == 42)
        assert(Storage.Get('table').name == 'ana')
        assert(Storage.Get('shared') == 'keeper')
        Storage.Set('again', true)
        "#,
    );
    let host = folder.host(&["keeper"]);
    clean(&host);
    assert_eq!(folder.kept("keeper", "again").as_deref(), Some("true"));
}

#[test]
fn database_queries_return_at_once_and_errors_raise() {
    let folder = Folder::new();
    folder.resource(
        "ledger",
        r#"
        assert(Database.Execute('CREATE TABLE ledger_rows (id INTEGER PRIMARY KEY, name TEXT, money INTEGER, note TEXT, real REAL)') == 0)
        assert(Database.Insert('INSERT INTO ledger_rows (name, money) VALUES (?, ?)', { 'ana', 100 }) == 1)
        assert(Database.Insert('INSERT INTO ledger_rows (name, money, note, real) VALUES (?, ?, ?, ?)', { 'bo', 5, 'x', 1.5 }) == 2)
        -- A hole in the list is NULL; a boolean is 1 or 0.
        assert(Database.Insert('INSERT INTO ledger_rows (name, note, money) VALUES (?, ?, ?)', { 'cy', nil, true }) == 3)

        local rows = Database.Query('SELECT * FROM ledger_rows ORDER BY id')
        assert(#rows == 3)
        assert(rows[1].name == 'ana' and rows[1].money == 100 and rows[1].note == nil)
        assert(math.type(rows[1].money) == 'integer')
        assert(rows[2].real == 1.5 and rows[2].note == 'x')
        assert(rows[3].money == 1)
        local some = Database.Query('SELECT name FROM ledger_rows WHERE money > ?', { 50 })
        assert(#some == 1 and some[1].name == 'ana')
        assert(#Database.Query('SELECT name FROM ledger_rows WHERE money > 1000') == 0)

        assert(Database.Scalar('SELECT COUNT(*) FROM ledger_rows') == 3)
        assert(Database.Scalar('SELECT name FROM ledger_rows WHERE id = ?', { 2 }) == 'bo')
        assert(Database.Scalar('SELECT name FROM ledger_rows WHERE id = 99') == nil)
        assert(Database.Scalar('SELECT note FROM ledger_rows WHERE id = 1') == nil)

        assert(Database.Execute('UPDATE ledger_rows SET money = money + ? WHERE money < ?', { 10, 50 }) == 2)
        assert(Database.Execute('DELETE FROM ledger_rows WHERE id = ?', { 99 }) == 0)
        assert(Database.Execute('CREATE INDEX ledger_names ON ledger_rows (name)') == 0, 'a table or index changes no row')

        local function fails(pattern, fn, ...)
            local ok, why = pcall(fn, ...)
            assert(not ok, 'expected a failure: ' .. pattern)
            assert(tostring(why):find(pattern), tostring(why))
        end
        fails('Database.Query: Wrong number of parameters', Database.Query, 'SELECT name FROM ledger_rows WHERE money > ?')
        fails('Database.Query: no such table', Database.Query, 'SELECT * FROM missing')
        fails('Database.Execute:', Database.Execute, 'NOT SQL AT ALL')
        fails('Database.Query: argument 1 %(sql%) must be a string', Database.Query, nil)
        fails('Database.Insert: argument 2 %(params%) must be a table', Database.Insert, 'SELECT 1', 5)
        fails('value 1 must be a string, a number, a boolean or nil, not a Vector3', Database.Query, 'SELECT ?', { Vector3(1, 2, 3) })
        fails('has the key name', Database.Query, 'SELECT ?', { name = 'x' })
        fails('Database.Scalar: argument 1 %(sql%) is 70000 bytes', Database.Scalar, string.rep(' ', 70000))
        fails('Database.Execute: not authorized', Database.Execute, 'PRAGMA user_version = 3')

        -- All or none.
        assert(Database.Transaction({
            { sql = 'INSERT INTO ledger_rows (name, money) VALUES (?, ?)', params = { 'dee', 1 } },
            { sql = 'UPDATE ledger_rows SET money = 0 WHERE name = ?', params = { 'ana' } },
            { sql = 'DELETE FROM ledger_rows WHERE name = \'bo\'' },
        }) == true)
        assert(Database.Scalar('SELECT money FROM ledger_rows WHERE name = ?', { 'ana' }) == 0)
        assert(Database.Scalar('SELECT COUNT(*) FROM ledger_rows') == 3)
        fails('Database.Transaction: no such table', Database.Transaction, {
            { sql = 'INSERT INTO ledger_rows (name, money) VALUES (?, ?)', params = { 'eve', 1 } },
            { sql = 'INSERT INTO missing VALUES (1)' },
        })
        assert(Database.Scalar('SELECT COUNT(*) FROM ledger_rows WHERE name = ?', { 'eve' }) == 0, 'none kept')
        local many = {}
        for i = 1, 65 do many[i] = { sql = 'SELECT 1' } end
        fails('Database.Transaction: at most 64 statements', Database.Transaction, many)
        many[65] = nil
        assert(Database.Transaction(many))
        fails("statement 1 has no 'query'", Database.Transaction, { { query = 'SELECT 1' } })
        fails('statement 1 is', Database.Transaction, { 'SELECT 1' })
        fails('Database.Transaction: argument 1 %(statements%) must be a table', Database.Transaction, 'SELECT 1')
        Storage.Set('done', true)
        "#,
    );
    let host = folder.host(&["ledger"]);
    clean(&host);
    assert_eq!(folder.kept("ledger", "done").as_deref(), Some("true"));
}

#[test]
fn hook_handlers_wait_and_await_around_the_database() {
    let folder = Folder::new();
    folder.resource(
        "waiter",
        r#"
        Database.Execute('CREATE TABLE waiter_log (word TEXT)')
        Event.On('waiter:go', function(word)
            Thread.Wait(30)
            local promise = Promise.New()
            Timer.After(20, function()
                promise:Resolve(Database.Insert('INSERT INTO waiter_log VALUES (?)', { word }))
            end)
            local id = promise:Await()
            Storage.Set('logged', { id = id, words = Database.Scalar('SELECT COUNT(*) FROM waiter_log') })
        end)
        -- The script's own top level may wait too.
        Thread.Wait(10)
        Event.Emit('waiter:go', 'hello')
        "#,
    );
    let mut host = folder.host(&["waiter"]);
    for ms in (0..=200).step_by(10) {
        tick(&mut host, ms);
    }
    clean(&host);
    assert_eq!(
        folder.kept("waiter", "logged").as_deref(),
        Some(r#"{"id":1,"words":1}"#)
    );
}

#[test]
fn without_the_server_the_groups_say_so() {
    // The runtime alone has the classes but not the server's primitives.
    let mut runtime = romevi_script::Runtime::new();
    let files = std::collections::BTreeMap::from([
        ("manifest.toml".into(), b"scripts = ['main.lua']".to_vec()),
        (
            "main.lua".into(),
            br#"
            local ok, why = pcall(Storage.Get, 'k')
            assert(not ok and why:find('storage needs the server'), why)
            ok, why = pcall(Database.Query, 'SELECT 1')
            assert(not ok and why:find('the database needs the server'), why)
            ok, why = pcall(Bucket.All)
            assert(not ok and why:find('routing buckets need the server'), why)
            assert(Bucket.Get(3).Id == 3)
            "#
            .to_vec(),
        ),
    ]);
    let bundle = romevi_session::resource::cache::CachedResource {
        info: romevi_session::resource::ResourceInfo {
            name: "alone".into(),
            version_hash: romevi_session::resource::cache::version_hash(&files),
        },
        files,
    };
    runtime.start(&bundle).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

/// The database alone, as `open` makes it: what a statement may return, and how long it may run.
#[test]
fn queries_are_bounded_in_rows_kinds_time_and_reach() {
    let folder = Folder::new();
    let db = super::open(&folder.database()).unwrap();
    let db = db.lock().unwrap();
    let run = |sql: &str, operation: &str| super::query(&db, (sql, &[]), operation);
    let counted = |rows: usize| {
        format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) \
             SELECT i FROM n"
        )
    };
    let rows = run(&counted(4096), "query").unwrap();
    assert_eq!(rows.as_array().map(Vec::len), Some(4096));
    assert_eq!(
        run(&counted(4097), "query").unwrap_err().to_string(),
        "SQL row limit"
    );
    assert_eq!(
        run("SELECT x'00' AS b", "query").unwrap_err().to_string(),
        "SQL blobs are unsupported"
    );
    assert_eq!(
        run("SELECT 7 AS z, 8 AS a", "scalar").unwrap(),
        serde_json::json!(7)
    );
    // A query that would run for a long time is stopped at its deadline.
    let started = std::time::Instant::now();
    let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) \
                   SELECT count(*) FROM n";
    let error = run(endless, "scalar").unwrap_err().to_string();
    assert!(error.contains("interrupted"), "{error}");
    assert!(started.elapsed() < Duration::from_millis(600));
    // Nothing of the connection's settings, no other file and no native code.
    for refused in [
        "PRAGMA journal_mode",
        "SELECT load_extension('anything')",
        "SELECT LOAD_EXTENSION('anything')",
        "ATTACH DATABASE 'other.sqlite' AS other",
    ] {
        assert!(run(refused, "query").is_err(), "{refused}");
    }
    let parameterised = super::query(
        &db,
        (
            "ATTACH DATABASE ?1 AS other",
            &[rusqlite::types::Value::Text("other.sqlite".into())],
        ),
        "query",
    );
    assert!(parameterised.is_err());
}
