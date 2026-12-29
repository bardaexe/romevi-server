// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A connection to a PostgreSQL server. Times are UTC, as in the other databases.

use super::{
    Fault, Job, Kind, Link, NoLink, Options, Rows, Statement, Wants,
    mysql::{runtime, silent},
    postgres_values::{Raw, Sent, received},
    tables::Table,
    text, tls,
};
use futures_util::TryStreamExt;
use serde_json::{Value as Json, json};
use std::{collections::HashMap, time::Duration};
use tokio::{runtime::Runtime, time::timeout};
use tokio_postgres::{
    Client, Config, Error, NoTls, Row,
    config::SslMode,
    error::{Severity, SqlState},
};
use tokio_postgres_rustls::MakeRustlsConnect;

/// How long a new connection may take.
const CONNECT_WITHIN: Duration = Duration::from_secs(5);
/// How long an idle connection has to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

pub(crate) struct Postgres {
    // Before the runtime: it closes on it.
    pub(crate) client: Client,
    pub(crate) runtime: Runtime,
    tls: Option<MakeRustlsConnect>,
    version: String,
    /// The column that counts up of each table a row was inserted into, by the table's number.
    counting: HashMap<u32, Option<i16>>,
}

/// An error with what led to it: the library's own text leaves that out.
fn whole(error: &Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        text.push_str(&format!(": {inner}"));
        source = inner.source();
    }
    text
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let Some(server) = error.as_db_error() else {
            return Self::Lost(format!(
                "the connection to the database broke: {}",
                whole(&error)
            ));
        };
        let mut text = server.message().to_owned();
        for more in [server.detail(), server.hint()].into_iter().flatten() {
            text.push_str(&format!(" ({more})"));
        }
        // The server ends the connection after these: a restart, or an administrator.
        let last = [Severity::Fatal, Severity::Panic];
        match server.parsed_severity() {
            Some(severity) if last.contains(&severity) => {
                Self::Lost(format!("the connection to the database broke: {text}"))
            }
            _ => Self::Refused(text),
        }
    }
}

impl From<Error> for NoLink {
    fn from(error: Error) -> Self {
        if let Some(server) = error.as_db_error() {
            let lasting = [
                SqlState::INVALID_PASSWORD,
                SqlState::INVALID_AUTHORIZATION_SPECIFICATION,
                SqlState::INVALID_CATALOG_NAME,
            ];
            return Self {
                lasting: lasting.contains(server.code()),
                why: server.message().to_owned(),
            };
        }
        let why = whole(&error);
        let hint = tls::hint(&why);
        Self {
            lasting: hint != why,
            why: hint,
        }
    }
}

impl Postgres {
    pub(crate) fn connect(options: &Options) -> Result<Self, NoLink> {
        let way = tls::way(options)?;
        let tls = match way.encrypted {
            true => Some(MakeRustlsConnect::new(tls::client(options)?)),
            false => None,
        };
        let mut config = Config::new();
        config
            .port(options.port)
            .user(&options.user)
            .dbname(&options.name)
            .application_name("romevi-server")
            .ssl_mode(match tls {
                Some(_) => SslMode::Require,
                None => SslMode::Disable,
            });
        for address in way.addresses {
            // The certificate is checked against the name, whichever address answers.
            config.host(&options.host).hostaddr(address);
        }
        if let Some(password) = &options.password {
            config.password(password.text());
        }
        let runtime = runtime()?;
        let opened =
            runtime.block_on(async { timeout(CONNECT_WITHIN, open(&config, tls.clone())).await });
        let (client, version) = opened.map_err(|_| silent(options))??;
        Ok(Self {
            client,
            runtime,
            tls,
            version: format!("PostgreSQL {version}"),
            counting: HashMap::new(),
        })
    }

    /// Stops the statement under way: closing the connection alone would leave the server at it.
    fn cancel(&self) {
        let token = self.client.cancel_token();
        let tls = self.tls.clone();
        let cancelled = self.runtime.block_on(async {
            timeout(ANSWER_WITHIN, async {
                match tls {
                    Some(tls) => token.cancel_query(tls).await,
                    None => token.cancel_query(NoTls).await,
                }
            })
            .await
        });
        if !matches!(cancelled, Ok(Ok(()))) {
            debug!(
                "server",
                "a statement that took too long could not be stopped"
            );
        }
    }
}

/// Connects, and leaves the connection's own work to the runtime.
async fn open(config: &Config, tls: Option<MakeRustlsConnect>) -> Result<(Client, String), Error> {
    let client = match tls {
        Some(tls) => {
            let (client, connection) = config.connect(tls).await?;
            tokio::spawn(connection);
            client
        }
        None => {
            let (client, connection) = config.connect(NoTls).await?;
            tokio::spawn(connection);
            client
        }
    };
    // The forms values are read and written in as text, for backups and moves.
    let setup = "SET TIME ZONE 'UTC'; SET DateStyle = 'ISO'; SET bytea_output = 'hex'";
    client.batch_execute(setup).await?;
    let version = client.query_one("SHOW server_version", &[]).await?;
    let version = version.try_get(0)?;
    Ok((client, version))
}

impl Link for Postgres {
    fn run(&mut self, job: &Job, limit: Duration) -> Result<Json, Fault> {
        let mut work = Work {
            client: &self.client,
            counting: &mut self.counting,
        };
        let done = self
            .runtime
            .block_on(async { timeout(limit, work.job(job)).await });
        done.unwrap_or_else(|_| {
            self.cancel();
            Err(Fault::late(limit))
        })
    }

    fn answers(&mut self) -> bool {
        let asked = self
            .runtime
            .block_on(async { timeout(ANSWER_WITHIN, self.client.batch_execute("")).await });
        matches!(asked, Ok(Ok(())))
    }

    fn version(&self) -> String {
        self.version.clone()
    }
}

/// A job under way.
struct Work<'a> {
    client: &'a Client,
    counting: &'a mut HashMap<u32, Option<i16>>,
}

impl Work<'_> {
    async fn job(&mut self, job: &Job) -> Result<Json, Fault> {
        match job {
            Job::One(wants, statement) => self.one(*wants, statement).await,
            Job::Together(statements) => {
                self.client.batch_execute("BEGIN").await?;
                let done = self.all(statements).await;
                self.end(done.map(|()| Json::Bool(true))).await
            }
            Job::Columns(name) => self.columns(name).await,
            Job::Create(table) => self.create(table).await,
        }
    }

    async fn all(&mut self, statements: &[Statement]) -> Result<(), Fault> {
        for statement in statements {
            self.one(Wants::Changed, statement).await?;
        }
        Ok(())
    }

    /// Keeps what the transaction did when it went well, else nothing of it.
    async fn end(&self, done: Result<Json, Fault>) -> Result<Json, Fault> {
        match &done {
            Ok(_) => self.client.batch_execute("COMMIT").await?,
            Err(fault) if fault.is_harmless() => self.client.batch_execute("ROLLBACK").await?,
            Err(_) => {}
        }
        done
    }

    async fn one(&mut self, wants: Wants, statement: &Statement) -> Result<Json, Fault> {
        let (mut sql, _) = text::numbered(&statement.sql);
        let own_returning = text::has_word(Kind::Postgres, &statement.sql, "RETURNING");
        if wants == Wants::Id && !own_returning {
            // On a line of its own: a comment may end the statement.
            sql.truncate(sql.trim_end().trim_end_matches(';').len());
            sql.push_str("\nRETURNING *");
        }
        let prepared = self.client.prepare(&sql).await?;
        let values = statement.fitted(prepared.params().len())?;
        let rows = self
            .client
            .query_raw(&prepared, values.into_iter().map(Sent))
            .await?;
        let mut rows = std::pin::pin!(rows);
        let names = prepared
            .columns()
            .iter()
            .map(|column| column.name().to_owned());
        let mut answer = Rows::of(names.collect());
        let mut last = None;
        while let Some(row) = rows.try_next().await? {
            match wants {
                Wants::Rows => answer.push(values_of(&row)?)?,
                Wants::First if last.is_none() => answer.push(values_of(&row)?)?,
                _ => {}
            }
            last = Some(row);
        }
        match wants {
            Wants::Rows => Ok(answer.done()),
            Wants::First => Ok(answer.first()),
            Wants::Changed if text::reads(Kind::Postgres, &statement.sql) => Ok(json!(0)),
            Wants::Changed => Ok(json!(rows.rows_affected().unwrap_or_default())),
            Wants::Id => match last {
                Some(row) if own_returning => value_of(&row, 0),
                Some(row) => self.id_of(&row).await,
                None => Ok(json!(0)),
            },
        }
    }

    /// The value of the column that counts up in an inserted row; 0 when its table has none.
    async fn id_of(&mut self, row: &Row) -> Result<Json, Fault> {
        let Some(table) = row.columns().iter().find_map(|column| column.table_oid()) else {
            return Ok(json!(0));
        };
        let counting = match self.counting.get(&table) {
            Some(known) => *known,
            None => {
                let found = self
                    .client
                    .query_opt(
                        "SELECT a.attnum FROM pg_attribute a LEFT JOIN pg_attrdef d \
                         ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                         WHERE a.attrelid = $1 AND a.attnum > 0 AND NOT a.attisdropped \
                         AND (a.attidentity <> '' OR pg_get_expr(d.adbin, d.adrelid) LIKE 'nextval(%') \
                         ORDER BY a.attnum LIMIT 1",
                        &[&table],
                    )
                    .await?;
                let found = found.map(|row| row.try_get(0)).transpose()?;
                self.counting.insert(table, found);
                found
            }
        };
        let place = row
            .columns()
            .iter()
            .position(|column| counting.is_some() && column.column_id() == counting);
        place.map_or(Ok(json!(0)), |place| value_of(row, place))
    }

    async fn create(&mut self, table: &Table) -> Result<Json, Fault> {
        if !self.columns(&table.name).await?.is_null() {
            return Ok(Json::Bool(false));
        }
        self.client.batch_execute("BEGIN").await?;
        let made = self
            .client
            .batch_execute(&table.statements(Kind::Postgres).join(";\n"))
            .await;
        let done = made.map(|()| Json::Bool(true)).map_err(Fault::from);
        self.end(done).await
    }

    async fn columns(&self, name: &str) -> Result<Json, Fault> {
        let rows = self
            .client
            .query(
                "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod), a.attnotnull, \
                 COALESCE(a.attnum = ANY (k.conkey), false) \
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 JOIN pg_attribute a ON a.attrelid = c.oid \
                 LEFT JOIN pg_constraint k ON k.conrelid = c.oid AND k.contype = 'p' \
                 WHERE n.nspname = current_schema() AND lower(c.relname) = lower($1) \
                 AND c.relkind IN ('r', 'p') AND a.attnum > 0 AND NOT a.attisdropped \
                 ORDER BY a.attnum",
                &[&name],
            )
            .await?;
        if rows.is_empty() {
            return Ok(Json::Null);
        }
        let list = rows.iter().map(|row| {
            Ok(json!({
                "name": row.try_get::<_, String>(0)?,
                "type": row.try_get::<_, String>(1)?,
                "notNull": row.try_get::<_, bool>(2)?,
                "primaryKey": row.try_get::<_, bool>(3)?,
            }))
        });
        Ok(Json::Array(list.collect::<Result<_, Error>>()?))
    }
}

fn values_of(row: &Row) -> Result<Vec<Json>, Fault> {
    (0..row.len()).map(|place| value_of(row, place)).collect()
}

fn value_of(row: &Row, place: usize) -> Result<Json, Fault> {
    let column = &row.columns()[place];
    match row.try_get::<_, Option<Raw<'_>>>(place)? {
        Some(raw) => received(column.type_(), raw, column.name()),
        None => Ok(Json::Null),
    }
}
