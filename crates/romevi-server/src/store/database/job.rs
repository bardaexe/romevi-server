// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resources' database is asked, and why there may be no answer.

use super::tables;
use std::time::Duration;

/// A value for a `?`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
}

/// A statement and the values of its `?`s.
#[derive(Clone, Debug)]
pub(crate) struct Statement {
    pub sql: String,
    pub values: Vec<Value>,
    /// The script's list did not say how many it holds, so nils at its end may be missing.
    pub open: bool,
}

impl Statement {
    /// A statement that takes exactly `values`.
    pub(crate) fn new(sql: impl Into<String>, values: Vec<Value>) -> Self {
        Self {
            sql: sql.into(),
            values,
            open: false,
        }
    }

    /// The values for `placeholders` `?`s: an open list's missing ones are `NULL`; any other
    /// difference is an error.
    pub(super) fn fitted(&self, placeholders: usize) -> Result<Vec<Value>, Fault> {
        let mut values = self.values.clone();
        if self.open && values.len() < placeholders {
            values.resize(placeholders, Value::Null);
        }
        if values.len() == placeholders {
            return Ok(values);
        }
        Err(Fault::Refused(format!(
            "the statement has {placeholders} ? and was given {} values",
            values.len()
        )))
    }
}

/// What a script wants back of a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wants {
    /// Its rows.
    Rows,
    /// The first column of its first row.
    First,
    /// The id of the row it made.
    Id,
    /// How many rows it changed.
    Changed,
}

/// Work for a connection.
#[derive(Clone, Debug)]
pub(crate) enum Job {
    One(Wants, Statement),
    /// All of them, or none.
    Together(Vec<Statement>),
    /// The columns of a table, null when there is no such table.
    Columns(String),
    /// Makes a table, unless there is one of its name: whether it did.
    Create(tables::Table),
}

/// Why a job has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The database refused it, or its answer cannot be given; the connection is good.
    Refused(String),
    /// It took too long: the connection is closed with it.
    Late(String),
    /// The connection broke.
    Lost(String),
}

impl Fault {
    pub(crate) fn message(&self) -> &str {
        let (Self::Refused(why) | Self::Late(why) | Self::Lost(why)) = self;
        why
    }

    /// Whether the connection can go on.
    pub(super) fn is_harmless(&self) -> bool {
        matches!(self, Self::Refused(_))
    }

    /// A job that was stopped after `limit`.
    pub(super) fn late(limit: Duration) -> Self {
        Self::Late(format!(
            "it took longer than {} ms and was stopped (timeout_ms under [database] in server.toml)",
            limit.as_millis()
        ))
    }
}

impl From<Fault> for anyhow::Error {
    fn from(fault: Fault) -> Self {
        Self::msg(fault.message().to_owned())
    }
}
