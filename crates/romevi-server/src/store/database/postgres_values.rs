// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Values from and for PostgreSQL. What a script sends goes as text, which the server reads as
//! the type the statement needs there; what comes back is in the types' binary forms.

use super::{Fault, Value, decimal, unsupported};
use chrono::{Duration as Span, NaiveDate, NaiveDateTime};
use serde_json::{Value as Json, json};
use std::error::Error;
use tokio_postgres::types::{
    Format, FromSql, IsNull, Kind, ToSql, Type, private::BytesMut, to_sql_checked,
};

/// A script's value for a `?`.
#[derive(Debug)]
pub(super) struct Sent(pub Value);

impl ToSql for Sent {
    fn to_sql(
        &self,
        _type: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
        match &self.0 {
            Value::Null => return Ok(IsNull::Yes),
            Value::Integer(whole) => out.extend_from_slice(whole.to_string().as_bytes()),
            Value::Real(number) => out.extend_from_slice(number.to_string().as_bytes()),
            Value::Text(text) => out.extend_from_slice(text.as_bytes()),
        }
        Ok(IsNull::No)
    }

    fn accepts(_type: &Type) -> bool {
        true
    }

    fn encode_format(&self, _type: &Type) -> Format {
        Format::Text
    }

    to_sql_checked!();
}

/// A column's bytes, as they came.
pub(crate) struct Raw<'a>(pub &'a [u8]);

impl<'a> FromSql<'a> for Raw<'a> {
    fn from_sql(_type: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn Error + Sync + Send>> {
        Ok(Self(raw))
    }

    fn accepts(_type: &Type) -> bool {
        true
    }
}

/// A column's value for a script.
pub(super) fn received(kind: &Type, raw: Raw<'_>, column: &str) -> Result<Json, Fault> {
    let bytes = raw.0;
    let broken = || Fault::Refused(format!("the column {column} came broken"));
    let whole = |read: Option<i64>| read.map(Json::from).ok_or_else(broken);
    match *kind {
        Type::BOOL => whole(bytes.first().map(|byte| i64::from(*byte != 0))),
        Type::INT2 => whole(fixed(bytes).map(|raw| i64::from(i16::from_be_bytes(raw)))),
        Type::INT4 => whole(fixed(bytes).map(|raw| i64::from(i32::from_be_bytes(raw)))),
        Type::INT8 => whole(fixed(bytes).map(i64::from_be_bytes)),
        Type::OID => whole(fixed(bytes).map(|raw| i64::from(u32::from_be_bytes(raw)))),
        Type::FLOAT4 => fixed(bytes)
            .map(|raw| json!(f32::from_be_bytes(raw)))
            .ok_or_else(broken),
        Type::FLOAT8 => fixed(bytes)
            .map(|raw| json!(f64::from_be_bytes(raw)))
            .ok_or_else(broken),
        Type::NUMERIC => numeric(bytes).map(|text| decimal(&text)).ok_or_else(broken),
        Type::TIMESTAMP | Type::TIMESTAMPTZ => fixed(bytes)
            .and_then(|raw| moment(i64::from_be_bytes(raw)))
            .map(|when| {
                json!(with_fraction(
                    when.format("%Y-%m-%d %H:%M:%S%.6f").to_string()
                ))
            })
            .ok_or_else(broken),
        Type::DATE => fixed(bytes)
            .and_then(|raw| {
                epoch()
                    .date()
                    .checked_add_signed(Span::days(i32::from_be_bytes(raw).into()))
            })
            .map(|day| json!(day.format("%Y-%m-%d").to_string()))
            .ok_or_else(broken),
        Type::TIME => fixed(bytes)
            .and_then(|raw| moment(i64::from_be_bytes(raw)))
            .map(|when| json!(with_fraction(when.format("%H:%M:%S%.6f").to_string())))
            .ok_or_else(broken),
        Type::UUID => Ok(json!(uuid(bytes))),
        Type::VOID => Ok(Json::Null),
        Type::BYTEA => Err(unsupported(column, "a blob")),
        // A version number stands before the text.
        Type::JSONB => text(bytes.get(1..).unwrap_or_default(), column),
        Type::TEXT
        | Type::VARCHAR
        | Type::BPCHAR
        | Type::NAME
        | Type::UNKNOWN
        | Type::JSON
        | Type::XML
        | Type::CHAR => text(bytes, column),
        _ if matches!(kind.kind(), Kind::Enum(_)) => text(bytes, column),
        _ => Err(unsupported(column, &format!("a {}", kind.name()))),
    }
}

fn text(bytes: &[u8], column: &str) -> Result<Json, Fault> {
    let text = std::str::from_utf8(bytes).map_err(|_| unsupported(column, "no text"))?;
    Ok(json!(text))
}

fn fixed<const N: usize>(bytes: &[u8]) -> Option<[u8; N]> {
    bytes.try_into().ok()
}

/// PostgreSQL's times count from here.
fn epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2000, 1, 1)
        .unwrap_or_default()
        .and_time(chrono::NaiveTime::MIN)
}

fn moment(micros: i64) -> Option<NaiveDateTime> {
    epoch().checked_add_signed(Span::microseconds(micros))
}

/// A time written with its fraction, without one that is nothing.
fn with_fraction(text: String) -> String {
    text.strip_suffix(".000000")
        .map_or(text.clone(), str::to_owned)
}

fn uuid(bytes: &[u8]) -> String {
    let hex = hex_of(bytes);
    let mut out = String::with_capacity(36);
    for (index, digit) in hex.chars().enumerate() {
        if matches!(index, 8 | 12 | 16 | 20) {
            out.push('-');
        }
        out.push(digit);
    }
    out
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A `numeric` as text: groups of four digits, the first `weight` groups before the point.
fn numeric(bytes: &[u8]) -> Option<String> {
    const NEGATIVE: u16 = 0x4000;
    const NOT_A_NUMBER: u16 = 0xC000;
    let word = |index: usize| {
        let at = index * 2;
        Some(u16::from_be_bytes(fixed(bytes.get(at..at + 2)?)?))
    };
    let (count, weight) = (usize::from(word(0)?), i32::from(word(1)? as i16));
    let (sign, scale) = (word(2)?, usize::from(word(3)?));
    if sign >= NOT_A_NUMBER {
        return Some("NaN".to_owned());
    }
    /// The words before the digits: how many there are, the weight, the sign and the scale.
    const HEAD: usize = 4;
    let group = |place: i32| -> Option<u16> {
        match usize::try_from(place) {
            Ok(index) if index < count => word(HEAD + index),
            _ => Some(0),
        }
    };
    let mut whole = String::new();
    for place in 0..=weight {
        whole.push_str(&format!("{:04}", group(place)?));
    }
    let whole = whole.trim_start_matches('0');
    let mut fraction = String::new();
    let mut place = weight + 1;
    while fraction.len() < scale {
        fraction.push_str(&format!("{:04}", group(place)?));
        place += 1;
    }
    fraction.truncate(scale);
    let sign = if sign == NEGATIVE { "-" } else { "" };
    let whole = if whole.is_empty() { "0" } else { whole };
    Some(match fraction.is_empty() {
        true => format!("{sign}{whole}"),
        false => format!("{sign}{whole}.{fraction}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(words: &[u16]) -> String {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_be_bytes()).collect();
        numeric(&bytes).unwrap()
    }

    #[test]
    fn a_numeric_is_read_whole() {
        assert_eq!(number(&[2, 1, 0, 0, 1, 2345]), "12345");
        assert_eq!(number(&[2, 0, 0x4000, 2, 12, 3400]), "-12.34");
        assert_eq!(number(&[1, 1, 0, 0, 5]), "50000");
        assert_eq!(number(&[1, (-1_i16) as u16, 0, 4, 25]), "0.0025");
        assert_eq!(number(&[1, (-2_i16) as u16, 0, 6, 100]), "0.000001");
        assert_eq!(number(&[0, 0, 0, 2]), "0.00");
    }

    #[test]
    fn values_come_as_the_other_databases_give_them() {
        let read = |kind: Type, bytes: &[u8]| received(&kind, Raw(bytes), "c").unwrap();
        assert_eq!(read(Type::BOOL, &[1]), json!(1));
        assert_eq!(read(Type::INT4, &(-5_i32).to_be_bytes()), json!(-5));
        assert_eq!(read(Type::TEXT, b"hi"), json!("hi"));
        assert_eq!(read(Type::JSONB, b"\x01{}"), json!("{}"));
        let day = 24 * 60 * 60 * 1_000_000_i64;
        assert_eq!(
            read(Type::TIMESTAMP, &day.to_be_bytes()),
            json!("2000-01-02 00:00:00")
        );
        assert_eq!(
            read(Type::TIMESTAMP, &(day + 5).to_be_bytes()),
            json!("2000-01-02 00:00:00.000005")
        );
        assert_eq!(
            read(Type::DATE, &(-1_i32).to_be_bytes()),
            json!("1999-12-31")
        );
        assert_eq!(
            read(Type::UUID, &[0xab; 16]),
            json!("abababab-abab-abab-abab-abababababab")
        );
        assert!(received(&Type::BYTEA, Raw(b"x"), "c").is_err());
        assert!(received(&Type::INT4, Raw(b"x"), "c").is_err());
    }
}
