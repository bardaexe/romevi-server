// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A connection to a MySQL or MariaDB server.
//!
//! Each connection is set up so that the same SQL means what it does in the other databases:
//! double quotes are for names, `||` joins texts, a backslash is a backslash, a value that does
//! not fit is an error, `UPDATE` counts the rows it matched and times are UTC.

use super::{
    Fault, Job, Kind, Link, NoLink, Options, Rows, Statement, Wants, mysql_values, tables::Table,
    text, tls,
};
use mysql_async::{
    Conn, DriverError, Error, IoError, OptsBuilder, Params, SslOpts, prelude::Queryable,
};
use serde_json::{Value as Json, json};
use std::{net::IpAddr, time::Duration};
use tokio::{runtime::Runtime, time::timeout};

/// How long a new connection may take.
const CONNECT_WITHIN: Duration = Duration::from_secs(5);
/// How long an idle connection has to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// What every connection is set to first.
const SETUP: &str = "SET SESSION sql_mode = 'ANSI_QUOTES,PIPES_AS_CONCAT,NO_BACKSLASH_ESCAPES,STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION', time_zone = '+00:00'";
/// The server's errors that trying again does not change: no rights on the database, a wrong
/// user or password, no such database, and this address not allowed in.
const LASTING: [u16; 4] = [1044, 1045, 1049, 1130];

pub(crate) struct Mysql {
    // Before the runtime: it closes on it.
    pub(crate) connection: Conn,
    pub(crate) runtime: Runtime,
    options: OptsBuilder,
    version: String,
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        match error {
            Error::Server(server) => Self::Refused(server.message),
            Error::Driver(DriverError::MixedParams) => {
                Self::Refused("a statement's values go in through ? alone, not :name".to_owned())
            }
            other => Self::Lost(format!("the connection to the database broke: {other}")),
        }
    }
}

impl From<Error> for NoLink {
    fn from(error: Error) -> Self {
        match error {
            Error::Server(server) => Self {
                lasting: LASTING.contains(&server.code),
                why: server.message,
            },
            // Asked for after a wrong password, when the user may also log in in another way.
            Error::Driver(DriverError::UnknownAuthPlugin { name }) => Self {
                why: format!(
                    "the login was refused, or the user logs in with {name}, which this server cannot: check the password, or make a user with a password for the server"
                ),
                lasting: true,
            },
            Error::Io(IoError::Tls(error)) => Self {
                why: tls::hint(&error.to_string()),
                lasting: true,
            },
            other => {
                let why = other.to_string();
                let hint = tls::hint(&why);
                Self {
                    lasting: hint != why,
                    why: hint,
                }
            }
        }
    }
}

/// A runtime for one connection, on the thread that uses it.
pub(super) fn runtime() -> Result<Runtime, NoLink> {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|error| NoLink {
            why: format!("the server could not prepare a connection: {error}"),
            lasting: false,
        })
}

/// What is said of a server that does not answer.
pub(super) fn silent(options: &Options) -> NoLink {
    NoLink {
        why: format!(
            "{}:{} did not answer within {} seconds",
            options.host,
            options.port,
            CONNECT_WITHIN.as_secs()
        ),
        lasting: false,
    }
}

impl Mysql {
    pub(crate) fn connect(options: &Options) -> Result<Self, NoLink> {
        tls::choose_provider();
        let way = tls::way(options)?;
        let ssl = way.encrypted.then(|| {
            let own = options.ca_file.iter().map(|path| path.clone().into());
            SslOpts::default().with_root_certs(own.collect())
        });
        let theirs = OptsBuilder::default()
            .ip_or_hostname(options.host.clone())
            .tcp_port(options.port)
            .user(Some(options.user.clone()))
            .pass(
                options
                    .password
                    .as_ref()
                    .map(|password| password.text().to_owned()),
            )
            .db_name(Some(options.name.clone()))
            .client_found_rows(true)
            .prefer_socket(false)
            .ssl_opts(ssl)
            .init(vec![SETUP]);
        let runtime = runtime()?;
        let opened = runtime.block_on(async {
            let connecting = async {
                let (mut connection, theirs) = reached(&theirs, way.addresses).await?;
                let version: Option<String> = connection.query_first("SELECT VERSION()").await?;
                Ok::<_, Error>((connection, theirs, version.unwrap_or_default()))
            };
            timeout(CONNECT_WITHIN, connecting).await
        });
        let (connection, theirs, version) = opened.map_err(|_| silent(options))??;
        let version = match version.split_once("-MariaDB") {
            Some((number, _)) => format!("MariaDB {number}"),
            None => format!("MySQL {version}"),
        };
        Ok(Self {
            connection,
            runtime,
            options: theirs,
            version,
        })
    }

    /// Ends what the connection is doing, from a second one: closing it alone would leave the
    /// server at its work.
    fn kill(&mut self) {
        let (id, options) = (self.connection.id(), self.options.clone());
        let killed = self.runtime.block_on(async {
            timeout(ANSWER_WITHIN, async {
                let mut other = Conn::new(options).await?;
                other.query_drop(format!("KILL {id}")).await?;
                other.disconnect().await
            })
            .await
        });
        if !matches!(killed, Ok(Ok(()))) {
            debug!(
                "server",
                "a statement that took too long could not be stopped"
            );
        }
    }
}

/// A connection to the first of `addresses` that answers, and the options that lead to that one:
/// a statement can be stopped only where it runs.
async fn reached(
    options: &OptsBuilder,
    addresses: Vec<IpAddr>,
) -> Result<(Conn, OptsBuilder), Error> {
    let mut addresses = addresses.into_iter().peekable();
    loop {
        let one = addresses.next().map(|address| vec![address]);
        let options = options.clone().resolved_ips(one);
        match Conn::new(options.clone()).await {
            Ok(connection) => return Ok((connection, options)),
            Err(Error::Io(IoError::Io(_))) if addresses.peek().is_some() => {}
            Err(error) => return Err(error),
        }
    }
}

impl Link for Mysql {
    fn run(&mut self, job: &Job, limit: Duration) -> Result<Json, Fault> {
        let connection = &mut self.connection;
        let done = self
            .runtime
            .block_on(async { timeout(limit, work(connection, job)).await });
        done.unwrap_or_else(|_| {
            self.kill();
            Err(Fault::late(limit))
        })
    }

    fn answers(&mut self) -> bool {
        let connection = &mut self.connection;
        let asked = self
            .runtime
            .block_on(async { timeout(ANSWER_WITHIN, connection.ping()).await });
        matches!(asked, Ok(Ok(())))
    }

    fn version(&self) -> String {
        self.version.clone()
    }
}

async fn work(connection: &mut Conn, job: &Job) -> Result<Json, Fault> {
    match job {
        Job::One(wants, statement) => one(connection, *wants, statement).await,
        Job::Together(statements) => together(connection, statements).await,
        Job::Columns(name) => columns(connection, name).await,
        Job::Create(table) => create(connection, table).await,
    }
}

async fn one(connection: &mut Conn, wants: Wants, statement: &Statement) -> Result<Json, Fault> {
    let prepared = connection.prep(statement.sql.as_str()).await?;
    let values = statement.fitted(usize::from(prepared.num_params()))?;
    let values = match values.is_empty() {
        true => Params::Empty,
        false => Params::Positional(values.into_iter().map(mysql_values::sent).collect()),
    };
    let mut result = connection.exec_iter(&prepared, values).await?;
    // An answer with rows says nothing of rows changed or an id: the numbers are another
    // statement's.
    let answers_rows = result.columns().is_some_and(|columns| !columns.is_empty());
    let answer = match wants {
        Wants::Id | Wants::Changed if answers_rows => {
            let (mut rows, mut last) = (0, None);
            while let Some(row) = result.next().await? {
                (rows, last) = (rows + 1, Some(row));
            }
            let returning = text::has_word(Kind::Mysql, &statement.sql, "RETURNING");
            match (wants, last) {
                (Wants::Id, Some(row)) if returning => {
                    let columns = row.columns();
                    let first = row.unwrap().into_iter().zip(columns.iter()).next();
                    first.map_or(Ok(json!(0)), |(value, column)| {
                        mysql_values::received(value, column)
                    })?
                }
                (Wants::Changed, _) if returning => json!(rows),
                _ => json!(0),
            }
        }
        Wants::Id => json!(result.last_insert_id().unwrap_or_default()),
        Wants::Changed => json!(result.affected_rows()),
        Wants::Rows | Wants::First => {
            let columns = result.columns().unwrap_or_default();
            let names = columns.iter().map(|column| column.name_str().into_owned());
            let mut rows = Rows::of(names.collect());
            while let Some(row) = result.next().await? {
                let values = row.unwrap().into_iter().zip(columns.iter());
                let values = values.map(|(value, column)| mysql_values::received(value, column));
                rows.push(values.collect::<Result<_, _>>()?)?;
                if wants == Wants::First {
                    break;
                }
            }
            match wants {
                Wants::First => rows.first(),
                _ => rows.done(),
            }
        }
    };
    result.drop_result().await?;
    Ok(answer)
}

/// All of `statements`, or none. (A statement that makes or changes a table is kept at once,
/// with all before it: MySQL and MariaDB have no way to undo one.)
async fn together(connection: &mut Conn, statements: &[Statement]) -> Result<Json, Fault> {
    connection.query_drop("START TRANSACTION").await?;
    for statement in statements {
        if let Err(fault) = one(connection, Wants::Changed, statement).await {
            if fault.is_harmless() {
                connection.query_drop("ROLLBACK").await?;
            }
            return Err(fault);
        }
    }
    connection.query_drop("COMMIT").await?;
    Ok(Json::Bool(true))
}

async fn create(connection: &mut Conn, table: &Table) -> Result<Json, Fault> {
    if !columns(connection, &table.name).await?.is_null() {
        return Ok(Json::Bool(false));
    }
    for sql in table.statements(Kind::Mysql) {
        if let Err(error) = connection.query_drop(sql).await {
            // Nothing of a table that was made in part.
            let drop = format!("DROP TABLE IF EXISTS {}", text::quoted(&table.name));
            connection.query_drop(drop).await?;
            return Err(error.into());
        }
    }
    Ok(Json::Bool(true))
}

async fn columns(connection: &mut Conn, name: &str) -> Result<Json, Fault> {
    /// A column's name, its type, `YES` when it may be null, and `PRI` when it is in the key.
    type Row = (String, String, String, String);
    let rows: Vec<Row> = connection
        .exec(
            "SELECT c.COLUMN_NAME, c.COLUMN_TYPE, c.IS_NULLABLE, c.COLUMN_KEY \
             FROM information_schema.COLUMNS c JOIN information_schema.TABLES t \
             ON t.TABLE_SCHEMA = c.TABLE_SCHEMA AND t.TABLE_NAME = c.TABLE_NAME \
             WHERE c.TABLE_SCHEMA = DATABASE() AND LOWER(c.TABLE_NAME) = LOWER(?) \
             AND t.TABLE_TYPE = 'BASE TABLE' ORDER BY c.ORDINAL_POSITION",
            (name,),
        )
        .await?;
    if rows.is_empty() {
        return Ok(Json::Null);
    }
    let list = rows.into_iter().map(|(name, kind, nullable, key)| {
        json!({
            "name": name,
            "type": kind,
            "notNull": nullable == "NO",
            "primaryKey": key == "PRI",
        })
    });
    Ok(Json::Array(list.collect()))
}
