// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Values from and for MySQL and MariaDB.

use super::{Fault, Value, decimal, unsupported};
use mysql_async::{Column, Value as Theirs, consts::ColumnType};
use serde_json::{Value as Json, json};

/// The character set of bytes that are no text.
const BINARY: u16 = 63;

/// A script's value for a `?`.
pub(super) fn sent(value: Value) -> Theirs {
    match value {
        Value::Null => Theirs::NULL,
        Value::Integer(whole) => Theirs::Int(whole),
        Value::Real(number) => Theirs::Double(number),
        Value::Text(text) => Theirs::Bytes(text.into_bytes()),
    }
}

/// A column's value for a script.
pub(super) fn received(value: Theirs, column: &Column) -> Result<Json, Fault> {
    let kind = column.column_type();
    Ok(match value {
        Theirs::NULL => Json::Null,
        Theirs::Int(whole) => json!(whole),
        Theirs::UInt(whole) => i64::try_from(whole).map_or(json!(whole as f64), Json::from),
        Theirs::Float(number) => json!(number),
        Theirs::Double(number) => json!(number),
        Theirs::Bytes(bytes) => bytes_received(bytes, column)?,
        date @ Theirs::Date(..) if kind == ColumnType::MYSQL_TYPE_DATE => {
            let text = time_text(&date).unwrap_or_default();
            json!(text.split(' ').next())
        }
        time => json!(time_text(&time)),
    })
}

fn bytes_received(bytes: Vec<u8>, column: &Column) -> Result<Json, Fault> {
    use ColumnType::*;
    let name = column.name_str();
    match column.column_type() {
        MYSQL_TYPE_BIT => {
            let number = bytes
                .iter()
                .fold(0_i64, |sum, byte| (sum << 8) | i64::from(*byte));
            return Ok(json!(number));
        }
        MYSQL_TYPE_DECIMAL | MYSQL_TYPE_NEWDECIMAL => {
            return Ok(decimal(&String::from_utf8_lossy(&bytes)));
        }
        MYSQL_TYPE_TINY_BLOB | MYSQL_TYPE_MEDIUM_BLOB | MYSQL_TYPE_LONG_BLOB | MYSQL_TYPE_BLOB
            if column.character_set() == BINARY =>
        {
            return Err(unsupported(&name, "a blob"));
        }
        _ => {}
    }
    let text = String::from_utf8(bytes).map_err(|_| unsupported(&name, "a blob"))?;
    Ok(json!(text))
}

/// `2026-12-31 23:59:59`, or `23:59:59` for a time without a day, the fraction only when there
/// is one; none for any other value.
fn time_text(value: &Theirs) -> Option<String> {
    let (mut text, micros) = match *value {
        Theirs::Date(year, month, day, hour, minute, second, micros) => (
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"),
            micros,
        ),
        Theirs::Time(negative, days, hours, minutes, seconds, micros) => {
            const HOURS_OF_DAY: u32 = 24;
            let sign = if negative { "-" } else { "" };
            let hours = days * HOURS_OF_DAY + u32::from(hours);
            (
                format!("{sign}{hours:02}:{minutes:02}:{seconds:02}"),
                micros,
            )
        }
        _ => return None,
    };
    if micros > 0 {
        text.push_str(&format!(".{micros:06}"));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(kind: ColumnType, set: u16) -> Column {
        Column::new(kind).with_character_set(set)
    }

    #[test]
    fn values_come_as_the_other_databases_give_them() {
        use ColumnType::*;
        const UTF8: u16 = 255;
        let plain = column(MYSQL_TYPE_LONGLONG, BINARY);
        assert_eq!(received(Theirs::Int(-7), &plain).unwrap(), json!(-7));
        let sum = column(MYSQL_TYPE_NEWDECIMAL, BINARY);
        let bytes = |text: &str| Theirs::Bytes(text.as_bytes().to_vec());
        assert_eq!(received(bytes("12.00"), &sum).unwrap(), json!(12));
        assert_eq!(received(bytes("12.50"), &sum).unwrap(), json!(12.5));
        let text = column(MYSQL_TYPE_BLOB, UTF8);
        assert_eq!(received(bytes("hi"), &text).unwrap(), json!("hi"));
        assert!(received(bytes("hi"), &column(MYSQL_TYPE_BLOB, BINARY)).is_err());
        let moment = Theirs::Date(2026, 12, 3, 4, 5, 6, 0);
        let when = column(MYSQL_TYPE_DATETIME, BINARY);
        assert_eq!(
            received(moment.clone(), &when).unwrap(),
            json!("2026-12-03 04:05:06")
        );
        let day = column(MYSQL_TYPE_DATE, BINARY);
        assert_eq!(received(moment, &day).unwrap(), json!("2026-12-03"));
        let long = Theirs::Time(true, 1, 2, 3, 4, 5);
        assert_eq!(time_text(&long).unwrap(), "-26:03:04.000005");
    }
}
