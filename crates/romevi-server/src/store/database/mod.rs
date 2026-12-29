// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' database (`Database` in scripts): SQLite in the server's folder, or a MySQL,
//! MariaDB or PostgreSQL server the owner names under `[database]` ([`settings`]).
//!
//! Whatever it is, a statement goes the same way: it is given to the [`pool`], whose threads each
//! keep one connection ([`Link`]) and answer one job at a time, and whoever gave it takes the
//! answer when it is there ([`Ticket`]). So no script waits on the thread the scripts run on, and
//! a database that hangs holds up nothing but its own connections. The three links
//! ([`sqlite`], [`mysql`], [`postgres`]) give the same values for the same SQL as far as the
//! databases do; what differs in the SQL itself, `Database.CreateTable` ([`tables`]) and
//! `Database.Save` write for each.

pub(crate) mod bulk;
mod job;
pub mod mover;
mod mysql;
mod mysql_values;
mod pool;
mod postgres;
mod postgres_values;
mod rows;
pub mod settings;
mod sqlite;
pub(crate) mod tables;
pub(crate) mod text;
mod tls;

pub(crate) use job::{Fault, Job, Statement, Value, Wants};
pub(crate) use mysql::Mysql;
pub(crate) use pool::Database;
pub(crate) use postgres::Postgres;
use rows::{Rows, decimal, unsupported};
pub(crate) use settings::SETTINGS;
pub use settings::{Kind, Options};

use serde_json::Value as Json;
use std::time::Duration;

/// The most rows one query returns.
pub(crate) const MAX_ROWS: usize = 4096;
/// The largest string a resource stores.
pub(crate) const MAX_LENGTH: usize = 1_048_576;

/// One connection to a database, on the thread that owns it.
pub(crate) trait Link {
    /// Does `job`, all of it within `limit`.
    fn run(&mut self, job: &Job, limit: Duration) -> Result<Json, Fault>;
    /// Whether the database still answers on it, asked after it lay idle.
    fn answers(&mut self) -> bool;
    /// What it is connected to: `MariaDB 11.8.2`.
    fn version(&self) -> String;
}

/// What the MySQL, MariaDB or PostgreSQL server `options` describe is, asked with a connection
/// that is closed again; none for SQLite, which is a file.
pub fn asked(options: &Options) -> anyhow::Result<Option<String>> {
    if options.kind == Kind::Sqlite {
        return Ok(None);
    }
    match pool::connect(options) {
        Ok(link) => Ok(Some(format!("{} ({})", link.version(), options.place()))),
        Err(link) => anyhow::bail!("[database]: {}: {}", options.place(), link.why),
    }
}

/// Why no connection was made.
#[derive(Clone, Debug)]
pub(crate) struct NoLink {
    pub why: String,
    /// Trying again changes nothing: the user, the password, the database's name or the
    /// certificate is wrong.
    pub lasting: bool,
}

#[cfg(test)]
pub(crate) mod real_tests;
#[cfg(test)]
mod tests;
