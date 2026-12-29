// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a PostgreSQL database holds (its schema, `public` in most), for a backup. Everything is
//! read in the forms the database itself writes: values as text, and definitions with its own
//! functions for that.

use super::Plan;
use crate::store::database::{
    bulk::Bulk,
    text::{literal, quoted},
};
use anyhow::Context;

/// The schema the resources' tables are in.
const HERE: &str = "(SELECT oid FROM pg_namespace WHERE nspname = current_schema())";

/// Begins a transaction that sees one moment, and says what there is in it.
pub(super) fn plan(from: &mut Bulk, left_out: &mut Vec<String>) -> anyhow::Result<Plan> {
    from.execute("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")?;
    let tables = from.texts(&format!(
        "SELECT oid::text, relname::text FROM pg_class WHERE relnamespace = {HERE} AND relkind = 'r' AND NOT relispartition AND NOT EXISTS (SELECT 1 FROM pg_inherits i WHERE i.inhrelid = pg_class.oid OR i.inhparent = pg_class.oid) ORDER BY oid"
    ))?;
    let mut plan = Plan {
        before: Vec::new(),
        tables: Vec::new(),
        after: Vec::new(),
    };
    let views = views(from, &mut plan)?;
    if !tables.is_empty() {
        let names: Vec<String> = tables.iter().map(|row| quoted(&row[1])).collect();
        // Together, because they may point at each other. What else needs one of them stops the
        // restore with the database's own words, and nothing is lost.
        plan.before
            .push(format!("DROP TABLE IF EXISTS {}", names.join(", ")));
    }
    enums(from, &mut plan)?;
    let owned = sequences(from, &mut plan)?;
    for row in &tables {
        table(from, (&row[0], &row[1]), &mut plan)?;
    }
    plan.before.extend(owned);
    for sql in [
        // The rules between tables come last: every row they speak of is there.
        format!(
            "SELECT format('ALTER TABLE %I ADD CONSTRAINT %I %s', c.relname, k.conname, pg_get_constraintdef(k.oid)) FROM pg_constraint k JOIN pg_class c ON c.oid = k.conrelid WHERE c.relnamespace = {HERE} AND c.relkind = 'r' AND k.contype IN ('p', 'u', 'c', 'x', 'f') ORDER BY k.contype = 'f', k.oid"
        ),
        format!(
            "SELECT pg_get_indexdef(i.indexrelid) FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid WHERE c.relnamespace = {HERE} AND c.relkind = 'r' AND NOT EXISTS (SELECT 1 FROM pg_constraint k WHERE k.conindid = i.indexrelid AND k.contype IN ('p', 'u', 'x')) ORDER BY i.indexrelid"
        ),
        format!(
            "SELECT pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid WHERE c.relnamespace = {HERE} AND c.relkind = 'r' AND NOT t.tgisinternal ORDER BY t.oid"
        ),
    ] {
        let rows = from.texts(&sql)?;
        plan.after.extend(rows.into_iter().flatten());
    }
    plan.after.extend(views);
    leftovers(from, left_out)?;
    Ok(plan)
}

/// Removes the views first, the latest before those it may read from; gives back what makes
/// them again.
fn views(from: &mut Bulk, plan: &mut Plan) -> anyhow::Result<Vec<String>> {
    let views = from.texts(&format!(
        "SELECT CASE relkind WHEN 'm' THEN 'MATERIALIZED VIEW' ELSE 'VIEW' END, relname::text, pg_get_viewdef(oid) FROM pg_class WHERE relnamespace = {HERE} AND relkind IN ('v', 'm') AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = pg_class.oid AND d.deptype = 'e') ORDER BY oid"
    ))?;
    let drops = views.iter().rev();
    plan.before
        .extend(drops.map(|row| format!("DROP {} IF EXISTS {}", row[0], quoted(&row[1]))));
    let mut made: Vec<String> = views
        .iter()
        .map(|row| format!("CREATE {} {} AS {}", row[0], quoted(&row[1]), row[2]))
        .collect();
    let indexes = from.texts(&format!(
        "SELECT pg_get_indexdef(i.indexrelid) FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid WHERE c.relnamespace = {HERE} AND c.relkind = 'm'"
    ))?;
    made.extend(indexes.into_iter().flatten());
    Ok(made)
}

/// The types with a list of words. One that is there stays: other tables may use it.
fn enums(from: &mut Bulk, plan: &mut Plan) -> anyhow::Result<()> {
    let list = from.texts(&format!(
        "SELECT format('CREATE TYPE %I AS ENUM (%s)', t.typname, (SELECT string_agg(quote_literal(e.enumlabel), ', ' ORDER BY e.enumsortorder) FROM pg_enum e WHERE e.enumtypid = t.oid)) FROM pg_type t WHERE t.typnamespace = {HERE} AND t.typtype = 'e' ORDER BY t.oid"
    ))?;
    for sql in list.into_iter().flatten() {
        plan.before.push(format!(
            "DO $romevi$ BEGIN {sql}; EXCEPTION WHEN duplicate_object THEN NULL; END $romevi$"
        ));
    }
    Ok(())
}

/// The counters, but for those that belong to a column's own definition, which come with their
/// table. Gives back what ties a counter to its column, for when the tables are there.
fn sequences(from: &mut Bulk, plan: &mut Plan) -> anyhow::Result<Vec<String>> {
    let list = from.texts(&format!(
        "SELECT c.relname::text, format('AS %s INCREMENT %s MINVALUE %s MAXVALUE %s START %s CACHE %s %s', format_type(s.seqtypid, NULL), s.seqincrement, s.seqmin, s.seqmax, s.seqstart, s.seqcache, CASE WHEN s.seqcycle THEN 'CYCLE' ELSE 'NO CYCLE' END), COALESCE(d.deptype::text, ''), COALESCE(t.relname::text, ''), COALESCE(a.attname::text, '') \
         FROM pg_class c JOIN pg_sequence s ON s.seqrelid = c.oid \
         LEFT JOIN pg_depend d ON d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.refclassid = 'pg_class'::regclass AND d.refobjsubid > 0 AND d.deptype IN ('a', 'i') \
         LEFT JOIN pg_class t ON t.oid = d.refobjid \
         LEFT JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
         WHERE c.relnamespace = {HERE} AND c.relkind = 'S' ORDER BY c.oid"
    ))?;
    let mut owned = Vec::new();
    for row in list {
        let [name, how, tie, table, column] = <[String; 5]>::try_from(row)
            .ok()
            .context("the list of sequences")?;
        let place = from.texts(&format!(
            "SELECT last_value::text, is_called::text FROM {}",
            quoted(&name)
        ))?;
        let place = place.first().context("where a sequence is")?;
        let at = match tie.as_str() {
            "i" => format!(
                "pg_get_serial_sequence({}, {})",
                literal(&quoted(&table)),
                literal(&column)
            ),
            _ => {
                plan.before
                    .push(format!("DROP SEQUENCE IF EXISTS {}", quoted(&name)));
                plan.before
                    .push(format!("CREATE SEQUENCE {} {how}", quoted(&name)));
                literal(&quoted(&name))
            }
        };
        if tie == "a" {
            owned.push(format!(
                "ALTER SEQUENCE {} OWNED BY {}.{}",
                quoted(&name),
                quoted(&table),
                quoted(&column)
            ));
        }
        plan.after
            .push(format!("SELECT setval({at}, {}, {})", place[0], place[1]));
    }
    Ok(owned)
}

fn table(from: &mut Bulk, (oid, name): (&str, &str), plan: &mut Plan) -> anyhow::Result<()> {
    let list = from.texts(&format!(
        "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod), a.attnotnull::text, a.attidentity::text, a.attgenerated::text, COALESCE(pg_get_expr(d.adbin, d.adrelid), '') FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum WHERE a.attrelid = {oid} AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum"
    ))?;
    let (mut lines, mut columns, mut always) = (Vec::new(), Vec::new(), false);
    for row in list {
        let [column, kind, not_null, identity, computed, default] = <[String; 6]>::try_from(row)
            .ok()
            .context("the list of columns")?;
        let mut line = format!("{} {kind}", quoted(&column));
        line.push_str(&match (computed.as_str(), identity.as_str()) {
            ("", "a") => " GENERATED ALWAYS AS IDENTITY".to_owned(),
            ("", "d") => " GENERATED BY DEFAULT AS IDENTITY".to_owned(),
            ("", _) if default.is_empty() => String::new(),
            ("", _) => format!(" DEFAULT {default}"),
            ("v", _) => format!(" GENERATED ALWAYS AS ({default}) VIRTUAL"),
            _ => format!(" GENERATED ALWAYS AS ({default}) STORED"),
        });
        if not_null == "true" {
            line.push_str(" NOT NULL");
        }
        lines.push(line);
        always |= identity == "a";
        if computed.is_empty() {
            columns.push(column);
        }
    }
    plan.before.push(format!(
        "CREATE TABLE {} ({})",
        quoted(name),
        lines.join(", ")
    ));
    let texts: Vec<String> = columns
        .iter()
        .map(|column| format!("{}::text", quoted(column)))
        .collect();
    let texts = if texts.is_empty() {
        "'1'::text".to_owned()
    } else {
        texts.join(", ")
    };
    let sql = format!("SELECT {texts} FROM {}", quoted(name));
    plan.tables.push((name.to_owned(), columns, always, sql));
    Ok(())
}

/// What is in the schema and not in the backup.
fn leftovers(from: &mut Bulk, left_out: &mut Vec<String>) -> anyhow::Result<()> {
    let list = from.texts(&format!(
        "SELECT 'the partitioned, inherited or foreign table ' || relname FROM pg_class WHERE relnamespace = {HERE} AND (relkind IN ('p', 'f') OR (relkind = 'r' AND (relispartition OR EXISTS (SELECT 1 FROM pg_inherits i WHERE i.inhrelid = pg_class.oid OR i.inhparent = pg_class.oid)))) \
         UNION ALL SELECT 'the function ' || p.proname FROM pg_proc p WHERE p.pronamespace = {HERE} AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e')"
    ))?;
    left_out.extend(list.into_iter().flatten());
    Ok(())
}
