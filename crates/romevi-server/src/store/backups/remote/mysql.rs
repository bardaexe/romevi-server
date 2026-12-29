// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a MySQL or MariaDB database holds, for a backup.

use super::Plan;
use crate::store::database::{
    bulk::Bulk,
    text::{literal, quoted},
};
use anyhow::Context;

/// What a connection that restores is set to: tables may come before those they point at, and a
/// row whose id is 0 keeps it.
pub(super) const BEGIN: &[&str] = &[
    "SET SESSION foreign_key_checks = 0",
    "SET SESSION sql_mode = CONCAT(@@SESSION.sql_mode, ',NO_AUTO_VALUE_ON_ZERO')",
];

/// Begins a transaction that sees one moment, and says what there is in it.
pub(super) fn plan(from: &mut Bulk, left_out: &mut Vec<String>) -> anyhow::Result<Plan> {
    from.execute("SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ")?;
    from.execute("START TRANSACTION WITH CONSISTENT SNAPSHOT")?;
    let mut plan = Plan {
        before: Vec::new(),
        tables: Vec::new(),
        after: Vec::new(),
    };
    let tables = from.texts(
        "SELECT TABLE_NAME, TABLE_TYPE, COALESCE(ENGINE, '') FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME",
    )?;
    for row in tables {
        let [name, kind, engine] = <[String; 3]>::try_from(row)
            .ok()
            .context("the list of tables")?;
        if kind != "BASE TABLE" {
            left_out.push(format!("the {} {name}", kind.to_lowercase()));
            continue;
        }
        if !engine.eq_ignore_ascii_case("InnoDB") {
            left_out.push(format!(
                "changes made to the table {name} during the backup may be there in part: it is {engine}, not InnoDB"
            ));
        }
        table(from, name, &mut plan)?;
    }
    triggers(from, &mut plan)?;
    for (what, sql) in [
        (
            "",
            "SELECT LOWER(ROUTINE_TYPE), ROUTINE_NAME FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = DATABASE()",
        ),
        (
            "event ",
            "SELECT '', EVENT_NAME FROM information_schema.EVENTS WHERE EVENT_SCHEMA = DATABASE()",
        ),
    ] {
        for row in from.texts(sql)? {
            left_out.push(format!("the {what}{}", row.join(" ").trim()));
        }
    }
    Ok(plan)
}

fn table(from: &mut Bulk, name: String, plan: &mut Plan) -> anyhow::Result<()> {
    let shown = from.texts(&format!("SHOW CREATE TABLE {}", quoted(&name)))?;
    let made = shown
        .into_iter()
        .next()
        .and_then(|row| row.into_iter().nth(1));
    plan.before
        .push(format!("DROP TABLE IF EXISTS {}", quoted(&name)));
    plan.before
        .push(made.with_context(|| format!("how the table {name} was made"))?);
    // A computed column takes no value: it is computed again.
    let columns = from.texts(&format!(
        "SELECT COLUMN_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = {} AND COALESCE(GENERATION_EXPRESSION, '') = '' ORDER BY ORDINAL_POSITION",
        literal(&name)
    ))?;
    let columns: Vec<String> = columns.into_iter().flatten().collect();
    let names: Vec<String> = columns.iter().map(|column| quoted(column)).collect();
    let names = if names.is_empty() {
        "1".to_owned()
    } else {
        names.join(", ")
    };
    let sql = format!("SELECT {names} FROM {}", quoted(&name));
    plan.tables.push((name, columns, false, sql));
    Ok(())
}

fn triggers(from: &mut Bulk, plan: &mut Plan) -> anyhow::Result<()> {
    let list = from.texts(
        "SELECT TRIGGER_NAME, ACTION_TIMING, EVENT_MANIPULATION, EVENT_OBJECT_TABLE, ACTION_STATEMENT, SQL_MODE FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA = DATABASE() ORDER BY EVENT_OBJECT_TABLE, ACTION_TIMING, EVENT_MANIPULATION, ACTION_ORDER",
    )?;
    for row in list {
        let [name, timing, event, table, body, mode] = <[String; 6]>::try_from(row)
            .ok()
            .context("the list of triggers")?;
        // Read with the rules it was written with, by which its quotes mean what they did.
        let back = |name: &str| format!("`{}`", name.replace('`', "``"));
        plan.after
            .push(format!("SET SESSION sql_mode = {}", literal(&mode)));
        plan.after.push(format!(
            "CREATE TRIGGER {} {timing} {event} ON {} FOR EACH ROW {body}",
            back(&name),
            back(&table)
        ));
    }
    Ok(())
}
