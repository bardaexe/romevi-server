// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::store::world_file::TestWorld;
use serde_json::json;
use std::sync::Arc;

fn database(file: &TestWorld) -> Arc<Database> {
    Database::new(Options::sqlite(&file.0)).unwrap()
}

fn run(database: &Database, wants: Wants, sql: &str, values: Vec<Value>) -> Result<Json, Fault> {
    database.now(Job::One(wants, Statement::new(sql, values)))
}

#[test]
fn each_question_gets_its_kind_of_answer() {
    let file = TestWorld::new("answers");
    let database = database(&file);
    let columns = json!([
        { "name": "id", "type": "id" },
        { "name": "name", "type": "text", "length": 8, "unique": true },
        { "name": "money", "type": "number", "default": 0 },
    ]);
    let table = tables::Table::described("people".into(), columns).unwrap();
    assert_eq!(database.now(Job::Create(table.clone())), Ok(json!(true)));
    assert_eq!(database.now(Job::Create(table)), Ok(json!(false)));

    let insert = "INSERT INTO people (name) VALUES (?)";
    let text = |text: &str| Value::Text(text.into());
    let one = run(&database, Wants::Id, insert, vec![text("a")]);
    assert_eq!(one, Ok(json!(1)));
    let two = run(&database, Wants::Id, insert, vec![text("b")]);
    assert_eq!(two, Ok(json!(2)));
    let twice = run(&database, Wants::Id, insert, vec![text("b")]);
    assert!(matches!(twice, Err(Fault::Refused(_))));

    let changed = run(
        &database,
        Wants::Changed,
        "UPDATE people SET money = 5",
        vec![],
    );
    assert_eq!(changed, Ok(json!(2)));
    let sum = run(
        &database,
        Wants::First,
        "SELECT COUNT(*) FROM people",
        vec![],
    );
    assert_eq!(sum, Ok(json!(2)));
    let rows = run(
        &database,
        Wants::Rows,
        "SELECT id, name FROM people ORDER BY id",
        vec![],
    );
    assert_eq!(
        rows,
        Ok(json!([{ "id": 1, "name": "a" }, { "id": 2, "name": "b" }]))
    );
    let columns = database.now(Job::Columns("people".into())).unwrap();
    assert_eq!(columns[0]["primaryKey"], json!(true));
    assert_eq!(database.now(Job::Columns("nobody".into())), Ok(Json::Null));
}

#[test]
fn a_transaction_is_kept_whole_or_not_at_all() {
    let file = TestWorld::new("together");
    let database = database(&file);
    let plain = |sql: &str| Statement::new(sql, vec![]);
    let made = database.now(Job::Together(vec![
        plain("CREATE TABLE t (n INTEGER UNIQUE)"),
        plain("INSERT INTO t VALUES (1)"),
    ]));
    assert_eq!(made, Ok(json!(true)));
    let broken = database.now(Job::Together(vec![
        plain("INSERT INTO t VALUES (2)"),
        plain("INSERT INTO t VALUES (1)"),
    ]));
    assert!(broken.is_err());
    let count = run(&database, Wants::First, "SELECT COUNT(*) FROM t", vec![]);
    assert_eq!(count, Ok(json!(1)));
}

#[test]
fn values_have_to_fit_the_placeholders() {
    let two = |open| Statement {
        sql: String::new(),
        values: vec![Value::Integer(1)],
        open,
    };
    assert!(two(false).fitted(2).is_err());
    assert_eq!(
        two(true).fitted(2).unwrap(),
        [Value::Integer(1), Value::Null]
    );
    assert!(two(true).fitted(0).is_err());
}

#[test]
fn what_would_change_the_connection_is_refused() {
    let file = TestWorld::new("refused");
    let database = database(&file);
    for sql in ["BEGIN", "PRAGMA journal_mode = DELETE", "ATTACH 'x' AS y"] {
        assert!(
            run(&database, Wants::Changed, sql, vec![]).is_err(),
            "{sql}"
        );
    }
    let long = Value::Text("x".repeat(MAX_LENGTH + 1));
    assert!(run(&database, Wants::First, "SELECT ?", vec![long]).is_err());
}

#[test]
fn whole_decimals_are_whole_numbers() {
    assert_eq!(decimal("12"), json!(12));
    assert_eq!(decimal("-12.00"), json!(-12));
    assert_eq!(decimal("0.5"), json!(0.5));
    assert_eq!(decimal("NaN"), Json::Null);
}
