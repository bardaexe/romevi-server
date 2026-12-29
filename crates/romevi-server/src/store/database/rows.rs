// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An answer's rows and values, the same whichever database gave them.

use super::{Fault, MAX_ROWS};
use serde_json::Value as Json;

/// The most one answer holds, about: a resource's scripts have 16 MiB of memory in all.
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;

/// The rows of an answer as they come in, within the limits.
pub(super) struct Rows {
    pub(super) names: Vec<String>,
    list: Vec<Json>,
    bytes: usize,
    scalar: Json,
}

impl Rows {
    pub(super) fn of(names: Vec<String>) -> Self {
        Self {
            names,
            list: Vec::new(),
            bytes: 0,
            scalar: Json::Null,
        }
    }

    /// One more row, its columns in order.
    pub(super) fn push(&mut self, columns: Vec<Json>) -> Result<(), Fault> {
        if self.list.len() == MAX_ROWS {
            return Err(Fault::Refused(format!(
                "SQL row limit: a query gives at most {MAX_ROWS} rows (use LIMIT)"
            )));
        }
        self.bytes += columns.iter().map(weight).sum::<usize>();
        if self.bytes > MAX_ANSWER_BYTES {
            return Err(Fault::Refused(format!(
                "the answer is larger than {} MiB; ask for fewer rows or columns",
                MAX_ANSWER_BYTES / (1024 * 1024)
            )));
        }
        if self.list.is_empty() {
            self.scalar = columns.first().cloned().unwrap_or_default();
        }
        self.list.push(Json::Object(
            self.names.iter().cloned().zip(columns).collect(),
        ));
        Ok(())
    }

    /// The first column of the first row; null when there is none.
    pub(super) fn first(mut self) -> Json {
        self.scalar.take()
    }

    pub(super) fn done(self) -> Json {
        Json::Array(self.list)
    }
}

/// About how much memory a value takes.
fn weight(value: &Json) -> usize {
    size_of::<Json>() + value.as_str().map_or(0, str::len)
}

/// A decimal number as the database wrote it: whole when it is, so that a sum of whole numbers
/// is one in every database.
pub(super) fn decimal(text: &str) -> Json {
    let whole = match text.split_once('.') {
        Some((whole, rest)) if rest.bytes().all(|digit| digit == b'0') => whole,
        Some(_) => "",
        None => text,
    };
    match whole.parse::<i64>() {
        Ok(number) => Json::from(number),
        Err(_) => text.parse::<f64>().map_or(Json::Null, Json::from),
    }
}

/// What is said of a column no script value stands for.
pub(super) fn unsupported(column: &str, what: &str) -> Fault {
    Fault::Refused(format!(
        "the column {column} holds {what}, which a script cannot take; select it as text"
    ))
}
