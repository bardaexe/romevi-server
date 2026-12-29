// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whole tables in and out of a MySQL, MariaDB or PostgreSQL database, for a move from SQLite
//! (`super::mover`) and for backups (`crate::store::backups`): on a connection of their own,
//! without a statement's limit and without the limits of a script's values.

use super::{
    Fault, Kind, Mysql, Options, Postgres, Value,
    postgres_values::{Raw, Sent},
    text::{numbered, quoted},
};
use anyhow::Context;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::TryStreamExt;
use mysql_async::{Params, Value as Theirs, prelude::Queryable};
use serde_json::{Value as Json, json};
use std::time::Duration;
use tokio::time::timeout;

/// How long the database may be silent in the middle of a table.
const SILENT: Duration = Duration::from_secs(120);
/// The most rows one `INSERT` brings, and about the most bytes.
const ROWS_AT_ONCE: usize = 200;
const BYTES_AT_ONCE: usize = 1024 * 1024;
/// The most values one statement takes, in every database.
const VALUES_AT_ONCE: usize = 60_000;

/// A value of a table, exactly.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cell {
    Null,
    Integer(i64),
    Unsigned(u64),
    Single(f32),
    Real(f64),
    Text(String),
    Bytes(Vec<u8>),
    /// MySQL's: year, month, day, hour, minute, second, microseconds.
    Date([u32; 7]),
    /// MySQL's: negative (1), days, hours, minutes, seconds, microseconds.
    Time([u32; 6]),
}

impl Cell {
    /// As a backup writes it: a plain JSON value where that is exact, else an object that names
    /// what it is.
    pub(crate) fn written(&self) -> Json {
        match self {
            Self::Null => Json::Null,
            Self::Integer(whole) => json!(whole),
            Self::Unsigned(whole) => json!({ "u": whole.to_string() }),
            Self::Single(number) => json!({ "f": number.to_bits() }),
            Self::Real(number) => json!({ "r": number.to_bits().to_string() }),
            Self::Text(text) => json!(text),
            Self::Bytes(bytes) => json!({ "b": STANDARD.encode(bytes) }),
            Self::Date(parts) => json!({ "d": parts }),
            Self::Time(parts) => json!({ "t": parts }),
        }
    }

    /// What [`Cell::written`] wrote.
    pub(crate) fn read(value: Json) -> anyhow::Result<Self> {
        let fields = match value {
            Json::Null => return Ok(Self::Null),
            Json::String(text) => return Ok(Self::Text(text)),
            Json::Number(number) => {
                let whole = number.as_i64().context("a number that is not whole")?;
                return Ok(Self::Integer(whole));
            }
            Json::Object(fields) => fields,
            _ => anyhow::bail!("a value of no known kind"),
        };
        let (kind, held) = fields.into_iter().next().context("an empty value")?;
        let text = || held.as_str().context("a value without its text");
        Ok(match kind.as_str() {
            "u" => Self::Unsigned(text()?.parse()?),
            "f" => Self::Single(f32::from_bits(serde_json::from_value(held)?)),
            "r" => Self::Real(f64::from_bits(text()?.parse()?)),
            "b" => Self::Bytes(STANDARD.decode(text()?)?),
            "d" => Self::Date(serde_json::from_value(held)?),
            "t" => Self::Time(serde_json::from_value(held)?),
            _ => anyhow::bail!("a value of the unknown kind {kind}"),
        })
    }

    /// About how many bytes it is.
    fn weight(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Bytes(bytes) => bytes.len(),
            _ => size_of::<i64>(),
        }
    }

    fn for_mysql(self) -> anyhow::Result<Theirs> {
        Ok(match self {
            Self::Null => Theirs::NULL,
            Self::Integer(whole) => Theirs::Int(whole),
            Self::Unsigned(whole) => Theirs::UInt(whole),
            Self::Single(number) => Theirs::Float(number),
            Self::Real(number) => Theirs::Double(number),
            Self::Text(text) => Theirs::Bytes(text.into_bytes()),
            Self::Bytes(bytes) => Theirs::Bytes(bytes),
            Self::Date([year, month, day, hour, minute, second, micros]) => Theirs::Date(
                year.try_into()?,
                month.try_into()?,
                day.try_into()?,
                hour.try_into()?,
                minute.try_into()?,
                second.try_into()?,
                micros,
            ),
            Self::Time([negative, days, hours, minutes, seconds, micros]) => Theirs::Time(
                negative != 0,
                days,
                hours.try_into()?,
                minutes.try_into()?,
                seconds.try_into()?,
                micros,
            ),
        })
    }

    fn of_mysql(value: Theirs) -> Self {
        match value {
            Theirs::NULL => Self::Null,
            Theirs::Int(whole) => Self::Integer(whole),
            Theirs::UInt(whole) => Self::Unsigned(whole),
            Theirs::Float(number) => Self::Single(number),
            Theirs::Double(number) => Self::Real(number),
            Theirs::Bytes(bytes) => match String::from_utf8(bytes) {
                Ok(text) => Self::Text(text),
                Err(error) => Self::Bytes(error.into_bytes()),
            },
            Theirs::Date(year, month, day, hour, minute, second, micros) => Self::Date([
                year.into(),
                month.into(),
                day.into(),
                hour.into(),
                minute.into(),
                second.into(),
                micros,
            ]),
            Theirs::Time(negative, days, hours, minutes, seconds, micros) => Self::Time([
                negative.into(),
                days,
                hours.into(),
                minutes.into(),
                seconds.into(),
                micros,
            ]),
        }
    }

    /// PostgreSQL reads every type from its text.
    fn for_postgres(self) -> anyhow::Result<Sent> {
        Ok(Sent(match self {
            Self::Null => Value::Null,
            Self::Integer(whole) => Value::Integer(whole),
            Self::Unsigned(whole) => Value::Text(whole.to_string()),
            Self::Single(number) => Value::Text(number.to_string()),
            Self::Real(number) => Value::Real(number),
            Self::Text(text) => Value::Text(text),
            Self::Bytes(bytes) => Value::Text(format!("\\x{}", hex(&bytes))),
            Self::Date(_) | Self::Time(_) => anyhow::bail!("a MySQL time in a PostgreSQL backup"),
        }))
    }
}

/// Bytes in hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What takes each row of a table.
pub(crate) type EachRow<'a> = dyn FnMut(Vec<Cell>) -> anyhow::Result<()> + 'a;

/// A connection for whole tables.
pub(crate) enum Bulk {
    Mysql(Box<Mysql>),
    Postgres(Box<Postgres>),
}

impl Bulk {
    /// A connection to the MySQL, MariaDB or PostgreSQL database `options` describe.
    pub(crate) fn connect(options: &Options) -> anyhow::Result<Self> {
        let place = options.place();
        let failed = |link: super::NoLink| anyhow::anyhow!("{place}: {}", link.why);
        match options.kind {
            Kind::Sqlite => anyhow::bail!("SQLite is no database of its own server"),
            Kind::Mysql => Mysql::connect(options)
                .map(Box::new)
                .map(Self::Mysql)
                .map_err(failed),
            Kind::Postgres => Postgres::connect(options)
                .map(Box::new)
                .map(Self::Postgres)
                .map_err(failed),
        }
    }

    /// Runs statements without values, whatever they answer.
    pub(crate) fn execute(&mut self, sql: &str) -> anyhow::Result<()> {
        let done = match self {
            Self::Mysql(link) => {
                let connection = &mut link.connection;
                link.runtime
                    .block_on(async { connection.query_drop(sql).await })
                    .map_err(Fault::from)
            }
            Self::Postgres(link) => link
                .runtime
                .block_on(async { link.client.batch_execute(sql).await })
                .map_err(Fault::from),
        };
        done.map_err(anyhow::Error::from)
            .with_context(|| shortened(sql))
    }

    /// Gives each row `sql` answers to `each`. PostgreSQL's columns have to be selected as text.
    pub(crate) fn scan(&mut self, sql: &str, each: &mut EachRow<'_>) -> anyhow::Result<()> {
        let quiet = || format!("the database was silent for {} seconds", SILENT.as_secs());
        match self {
            Self::Mysql(link) => {
                let connection = &mut link.connection;
                link.runtime.block_on(async {
                    let mut rows = connection
                        .exec_iter(sql, Params::Empty)
                        .await
                        .map_err(Fault::from)?;
                    loop {
                        let next = timeout(SILENT, rows.next()).await.with_context(quiet)?;
                        let Some(row) = next.map_err(Fault::from)? else {
                            break;
                        };
                        each(row.unwrap().into_iter().map(Cell::of_mysql).collect())?;
                    }
                    rows.drop_result().await.map_err(Fault::from)?;
                    anyhow::Ok(())
                })
            }
            Self::Postgres(link) => link.runtime.block_on(async {
                let none: [&(dyn tokio_postgres::types::ToSql + Sync); 0] = [];
                let rows = link.client.query_raw(sql, none).await;
                let mut rows = std::pin::pin!(rows.map_err(Fault::from)?);
                loop {
                    let next = timeout(SILENT, rows.try_next()).await.with_context(quiet)?;
                    let Some(row) = next.map_err(Fault::from)? else {
                        return Ok(());
                    };
                    let mut cells = Vec::with_capacity(row.len());
                    for place in 0..row.len() {
                        let raw: Option<Raw<'_>> = row.try_get(place).map_err(Fault::from)?;
                        cells.push(match raw {
                            None => Cell::Null,
                            Some(Raw(bytes)) => Cell::Text(std::str::from_utf8(bytes)?.to_owned()),
                        });
                    }
                    each(cells)?;
                }
            }),
        }
        .with_context(|| shortened(sql))
    }

    /// Every row `sql` answers, its columns as text; for what the databases say of themselves.
    pub(crate) fn texts(&mut self, sql: &str) -> anyhow::Result<Vec<Vec<String>>> {
        let mut list = Vec::new();
        self.scan(sql, &mut |row| {
            let row = row.into_iter().map(|cell| match cell {
                Cell::Text(text) => text,
                Cell::Null => String::new(),
                Cell::Integer(whole) => whole.to_string(),
                Cell::Unsigned(whole) => whole.to_string(),
                other => other.written().to_string(),
            });
            list.push(row.collect());
            Ok(())
        })?;
        Ok(list)
    }

    /// Runs `sql` with the values of its `?`s.
    fn insert(&mut self, sql: &str, cells: Vec<Cell>) -> anyhow::Result<()> {
        let done = match self {
            Self::Mysql(link) => {
                let cells = cells.into_iter().map(Cell::for_mysql);
                let cells = Params::Positional(cells.collect::<anyhow::Result<_>>()?);
                let connection = &mut link.connection;
                link.runtime
                    .block_on(async { connection.exec_drop(sql, cells).await })
                    .map_err(Fault::from)
            }
            Self::Postgres(link) => {
                let cells = cells.into_iter().map(Cell::for_postgres);
                let cells = cells.collect::<anyhow::Result<Vec<_>>>()?;
                let (sql, _) = numbered(sql);
                let client = &link.client;
                link.runtime
                    .block_on(async {
                        let prepared = client.prepare(&sql).await?;
                        client.execute_raw(&prepared, cells).await
                    })
                    .map(|_| ())
                    .map_err(Fault::from)
            }
        };
        done.map_err(anyhow::Error::from)
    }
}

/// The beginning of a statement, for an error.
fn shortened(sql: &str) -> String {
    const MOST: usize = 120;
    sql.chars().take(MOST).collect()
}

/// Rows on their way into a table, many at a time.
pub(crate) struct Filling<'a> {
    table: &'a str,
    /// `INSERT INTO table (columns) `, and what stands between it and `VALUES`.
    head: String,
    columns: usize,
    waiting: Vec<Cell>,
    bytes: usize,
}

impl<'a> Filling<'a> {
    /// Rows for `columns` of `table`; `overriding` lets PostgreSQL take values for columns that
    /// always count up by themselves.
    pub(crate) fn new(table: &'a str, columns: &[String], overriding: bool) -> Self {
        let names: Vec<String> = columns.iter().map(|name| quoted(name)).collect();
        let overriding = if overriding {
            "OVERRIDING SYSTEM VALUE "
        } else {
            ""
        };
        Self {
            table,
            head: format!(
                "INSERT INTO {} ({}) {overriding}",
                quoted(table),
                names.join(", ")
            ),
            columns: columns.len(),
            waiting: Vec::new(),
            bytes: 0,
        }
    }

    pub(crate) fn push(&mut self, into: &mut Bulk, row: Vec<Cell>) -> anyhow::Result<()> {
        anyhow::ensure!(
            row.len() == self.columns,
            "a row of the table {} has {} values for {} columns",
            self.table,
            row.len(),
            self.columns
        );
        self.bytes += row.iter().map(Cell::weight).sum::<usize>();
        self.waiting.extend(row);
        let full = self.waiting.len() >= ROWS_AT_ONCE * self.columns
            || self.waiting.len() + self.columns > VALUES_AT_ONCE
            || self.bytes >= BYTES_AT_ONCE;
        if full { self.flush(into) } else { Ok(()) }
    }

    /// Sends what waits; the last call for a table.
    pub(crate) fn flush(&mut self, into: &mut Bulk) -> anyhow::Result<()> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        let row = format!("({})", vec!["?"; self.columns].join(", "));
        let rows = vec![row.as_str(); self.waiting.len() / self.columns].join(", ");
        let sql = format!("{}VALUES {rows}", self.head);
        self.bytes = 0;
        into.insert(&sql, std::mem::take(&mut self.waiting))
            .with_context(|| format!("filling the table {}", self.table))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_is_read_back_as_it_was_written() {
        for cell in [
            Cell::Null,
            Cell::Integer(i64::MIN),
            Cell::Unsigned(u64::MAX),
            Cell::Single(0.1),
            Cell::Real(-0.1),
            Cell::Real(f64::INFINITY),
            Cell::Text("é\n\"".into()),
            Cell::Bytes(vec![0, 255]),
            Cell::Date([2026, 12, 31, 23, 59, 59, 1]),
            Cell::Time([1, 34, 1, 2, 3, 4]),
        ] {
            let line = cell.written().to_string();
            let read = Cell::read(serde_json::from_str(&line).unwrap()).unwrap();
            assert_eq!(read, cell, "{line}");
        }
        for wrong in ["{}", "1.5", "[]", "{\"x\":1}", "{\"u\":1}"] {
            assert!(
                Cell::read(serde_json::from_str(wrong).unwrap()).is_err(),
                "{wrong}"
            );
        }
    }
}
