// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Database` from scripts with the tables on a real server (see
//! `store/database/real_tests.rs`).

use crate::resources::{api::storage, tests::Fixture};
use crate::store::database::{Database, real_tests::Real};
use romevi_script::Runtime;
use std::time::{Duration, Instant};

#[test]
fn a_script_makes_saves_and_reads_on_a_real_server() {
    let Some(real) = Real::new() else { return };
    let fixture = Fixture::new();
    let opened = storage::Opened {
        database: Database::new(real.options.clone()).unwrap(),
        ..storage::open(&fixture.0.join("framework.sqlite")).unwrap()
    };
    fixture.resource(
        "a",
        "scripts = ['server.lua']",
        r#"
        assert(Database.GetType() ~= 'sqlite')
        local columns = {
            { name = 'plate', type = 'text', length = 16, primaryKey = true },
            { name = 'seat', type = 'integer', primaryKey = true },
            { name = 'fuel', type = 'number', default = 100 },
            { name = 'stored', type = 'boolean', default = true },
        }
        assert(Database.CreateTable('garage', columns) and not Database.CreateTable('garage', columns))
        assert(Database.HasTable('garage') and #Database.Columns('garage') == 4)
        Database.CreateTable('sales', { { name = 'id', type = 'id' }, { name = 'item', type = 'text' } })
        assert(Database.Insert('INSERT INTO sales (item) VALUES (?)', { 'water' }) == 1)
        assert(Database.Insert('INSERT INTO sales (item) VALUES (?)', { nil }) == 2)
        assert(not pcall(Database.Execute, 'SET @a = 1'))

        local function saves()
            local keys = { 'plate', 'seat' }
            Database.Save('garage', { plate = 'A', seat = 1, stored = false }, keys)
            Database.Save('garage', { plate = 'A', seat = 1, fuel = 7.5 }, keys)
            Database.Save('garage', { plate = 'A', seat = 1 }, keys)
            Database.Save('garage', { plate = 'A', seat = 2 }, keys)
            local rows = Database.Query('SELECT * FROM garage ORDER BY seat')
            assert(#rows == 2 and rows[1].fuel == 7.5 and rows[1].stored == 0, Json.Encode(rows))
            assert(rows[2].fuel == 100 and rows[2].stored == 1, Json.Encode(rows))
            Database.Execute('DELETE FROM garage')
        end
        saves()
        assert(Database.Transaction({
            { sql = 'INSERT INTO sales (item) VALUES (?)', params = { 'a' } },
            { sql = 'DELETE FROM sales WHERE item = ?', params = { 'a' } },
        }))
        local others = 0
        Thread.Create(function()
            Thread.Wait(1)
            Thread.Create(function()
                saves()
                local ok, why = pcall(Database.Query, 'SELECT * FROM nowhere')
                assert(not ok and why:find('Database.Query'), why)
                Storage.Set('done', others > 0)
            end)
            while true do others = others + 1 Thread.Wait(0) end
        end)
        "#,
    );
    let mut runtime = Runtime::new();
    let kept = opened.kept.clone();
    storage::install(&mut runtime, opened, None);
    let bundles = crate::resources::catalog::load_selected(&fixture.0, &["a".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    let began = Instant::now();
    let mut done = None;
    while done.is_none() {
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        assert!(began.elapsed() < Duration::from_secs(60), "never done");
        runtime.tick(began.elapsed(), Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(1));
        let sql = "SELECT value FROM resource_kvp WHERE key = 'done'";
        let read = kept.lock().unwrap().query_row(sql, [], |row| row.get(0));
        done = read.ok();
    }
    assert_eq!(done, Some("true".to_owned()));
}
