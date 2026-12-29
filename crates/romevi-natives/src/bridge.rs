// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bytes of one call between the Lua runtime's module and the game it runs in, both in one
//! process: who calls with which arguments ([`write_call`], [`read_call`]), and what came back
//! ([`write_answer`], [`read_answer`]). A call of the game is made many times a frame, so nothing
//! is written as text here: a number is its eight bytes, a string its length and its bytes.
//!
//! The values are those of the table's wire form (the crate's documentation), each a byte that
//! names its kind and then what it holds; whole numbers are little-endian. A call is the length of
//! the resource's name (four bytes), the name, and its arguments as one list. An answer is a byte,
//! then the results as one list, or the game's reason in UTF-8.

use std::io::{self, Write};

use serde_json::{Map, Number, Value};

/// The kinds of a value.
const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
/// A whole number below zero, as `i64`.
const NEGATIVE: u8 = 3;
/// A whole number from zero on, as `u64`.
const WHOLE: u8 = 4;
const FRACTION: u8 = 5;
const TEXT: u8 = 6;
const LIST: u8 = 7;
const FIELDS: u8 = 8;

/// The kinds of an answer.
const RESULTS: u8 = 0;
const REFUSED: u8 = 1;

/// How deep a value may nest, as in the JSON everything else crosses as.
const MAX_DEPTH: usize = 128;

/// What was read is no call or answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the bytes are no call of the game")]
pub struct Malformed;

/// A call of `resource` with `args`, written into `into`. Fails when there is no room.
pub fn write_call(into: &mut impl Write, resource: &str, args: &[Value]) -> io::Result<()> {
    write_text(into, resource)?;
    write_list(into, args)
}

/// Who calls, and the arguments.
pub fn read_call(bytes: &[u8]) -> Result<(&str, Vec<Value>), Malformed> {
    let mut reader = Reader(bytes);
    let resource = reader.text()?;
    let args = reader.list(0)?;
    reader.end()?;
    Ok((resource, args))
}

/// What a call came to, written into `into`. Fails when there is no room.
pub fn write_answer(into: &mut impl Write, answer: &Result<Vec<Value>, String>) -> io::Result<()> {
    match answer {
        Ok(results) => {
            into.write_all(&[RESULTS])?;
            write_list(into, results)
        }
        Err(why) => {
            into.write_all(&[REFUSED])?;
            into.write_all(why.as_bytes())
        }
    }
}

/// What a call came to: its results, or the game's reason.
pub fn read_answer(bytes: &[u8]) -> Result<Result<Vec<Value>, String>, Malformed> {
    let mut reader = Reader(bytes);
    match reader.byte()? {
        RESULTS => {
            let results = reader.list(0)?;
            reader.end()?;
            Ok(Ok(results))
        }
        REFUSED => match std::str::from_utf8(reader.0) {
            Ok(why) => Ok(Err(why.to_owned())),
            Err(_) => Err(Malformed),
        },
        _ => Err(Malformed),
    }
}

fn write_length(into: &mut impl Write, length: usize) -> io::Result<()> {
    let length = u32::try_from(length).map_err(io::Error::other)?;
    into.write_all(&length.to_le_bytes())
}

fn write_text(into: &mut impl Write, text: &str) -> io::Result<()> {
    write_length(into, text.len())?;
    into.write_all(text.as_bytes())
}

fn write_list(into: &mut impl Write, values: &[Value]) -> io::Result<()> {
    write_length(into, values.len())?;
    values.iter().try_for_each(|value| write_value(into, value))
}

/// The byte of `kind` and the eight of `bytes`, in one write.
fn write_number(into: &mut impl Write, kind: u8, bytes: [u8; 8]) -> io::Result<()> {
    let mut number = [kind; 1 + size_of::<u64>()];
    number[1..].copy_from_slice(&bytes);
    into.write_all(&number)
}

fn write_value(into: &mut impl Write, value: &Value) -> io::Result<()> {
    match value {
        Value::Null => into.write_all(&[NULL]),
        Value::Bool(false) => into.write_all(&[FALSE]),
        Value::Bool(true) => into.write_all(&[TRUE]),
        Value::Number(number) => {
            if let Some(whole) = number.as_u64() {
                write_number(into, WHOLE, whole.to_le_bytes())
            } else if let Some(negative) = number.as_i64() {
                write_number(into, NEGATIVE, negative.to_le_bytes())
            } else {
                let fraction = number.as_f64().unwrap_or_default();
                write_number(into, FRACTION, fraction.to_le_bytes())
            }
        }
        Value::String(text) => {
            into.write_all(&[TEXT])?;
            write_text(into, text)
        }
        Value::Array(values) => {
            into.write_all(&[LIST])?;
            write_list(into, values)
        }
        Value::Object(fields) => {
            into.write_all(&[FIELDS])?;
            write_length(into, fields.len())?;
            fields.iter().try_for_each(|(name, value)| {
                write_text(into, name)?;
                write_value(into, value)
            })
        }
    }
}

/// What is left to read.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], Malformed> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or(Malformed)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const LENGTH: usize>(&mut self) -> Result<[u8; LENGTH], Malformed> {
        self.take(LENGTH)?.try_into().map_err(|_| Malformed)
    }

    fn byte(&mut self) -> Result<u8, Malformed> {
        self.array::<1>().map(|[byte]| byte)
    }

    /// A length or a count. Each thing counted takes a byte or more, so one above what is left is
    /// refused before room is made for it.
    fn length(&mut self) -> Result<usize, Malformed> {
        let length = u32::from_le_bytes(self.array()?) as usize;
        if length > self.0.len() {
            return Err(Malformed);
        }
        Ok(length)
    }

    fn text(&mut self) -> Result<&'a str, Malformed> {
        let length = self.length()?;
        std::str::from_utf8(self.take(length)?).map_err(|_| Malformed)
    }

    fn list(&mut self, depth: usize) -> Result<Vec<Value>, Malformed> {
        let count = self.length()?;
        (0..count).map(|_| self.value(depth)).collect()
    }

    fn value(&mut self, depth: usize) -> Result<Value, Malformed> {
        if depth > MAX_DEPTH {
            return Err(Malformed);
        }
        Ok(match self.byte()? {
            NULL => Value::Null,
            FALSE => Value::Bool(false),
            TRUE => Value::Bool(true),
            NEGATIVE => Value::from(i64::from_le_bytes(self.array()?)),
            WHOLE => Value::from(u64::from_le_bytes(self.array()?)),
            FRACTION => {
                let fraction = f64::from_le_bytes(self.array()?);
                Value::Number(Number::from_f64(fraction).ok_or(Malformed)?)
            }
            TEXT => Value::String(self.text()?.to_owned()),
            LIST => Value::Array(self.list(depth + 1)?),
            FIELDS => {
                let count = self.length()?;
                let fields = (0..count).map(|_| {
                    let name = self.text()?.to_owned();
                    Ok((name, self.value(depth + 1)?))
                });
                Value::Object(fields.collect::<Result<Map<_, _>, Malformed>>()?)
            }
            _ => return Err(Malformed),
        })
    }

    fn end(&self) -> Result<(), Malformed> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Malformed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn values() -> Vec<Value> {
        vec![
            json!(null),
            json!(true),
            json!(false),
            json!(0),
            json!(-1),
            json!(i64::MIN),
            json!(u64::MAX),
            json!(0.1f32),
            json!(1.0),
            json!("caf\u{e9}"),
            json!(""),
            json!([1, [2.5, []], {}]),
            json!({"struct": {"size": 8, "bytes": "00FF", "set": [[0, "int", -4]]}}),
        ]
    }

    #[test]
    fn a_call_and_its_results_arrive_as_they_were() {
        let mut bytes = Vec::new();
        write_call(&mut bytes, "hud", &values()).unwrap();
        assert_eq!(read_call(&bytes), Ok(("hud", values())));
        let mut bytes = Vec::new();
        write_answer(&mut bytes, &Ok(values())).unwrap();
        assert_eq!(read_answer(&bytes), Ok(Ok(values())));
        let mut bytes = Vec::new();
        write_answer(&mut bytes, &Err("the game's reason".into())).unwrap();
        assert_eq!(read_answer(&bytes), Ok(Err("the game's reason".into())));
    }

    #[test]
    fn a_whole_number_and_a_fraction_stay_what_they_are() {
        let mut bytes = Vec::new();
        write_answer(&mut bytes, &Ok(vec![json!(3), json!(3.0)])).unwrap();
        let results = read_answer(&bytes).unwrap().unwrap();
        assert!(results[0].is_u64() && results[1].is_f64());
    }

    #[test]
    fn bytes_cut_short_or_with_more_behind_them_are_refused() {
        let mut call = Vec::new();
        write_call(&mut call, "hud", &values()).unwrap();
        for length in 0..call.len() {
            assert_eq!(read_call(&call[..length]), Err(Malformed), "{length}");
        }
        call.push(0);
        assert_eq!(read_call(&call), Err(Malformed));
        assert_eq!(read_answer(&[]), Err(Malformed));
        assert_eq!(read_answer(&[9]), Err(Malformed));
        assert_eq!(read_answer(&[REFUSED, 0xFF]), Err(Malformed));
        // A count nothing could fill.
        assert_eq!(read_answer(&[RESULTS, 255, 255, 255, 255]), Err(Malformed));
        // A number JSON has no word for.
        let mut bytes = vec![RESULTS, 1, 0, 0, 0, FRACTION];
        bytes.extend(f64::NAN.to_le_bytes());
        assert_eq!(read_answer(&bytes), Err(Malformed));
    }

    #[test]
    fn values_nested_without_end_are_refused() {
        let mut bytes = vec![RESULTS, 1, 0, 0, 0];
        for _ in 0..=MAX_DEPTH {
            bytes.extend([LIST, 1, 0, 0, 0]);
        }
        bytes.push(NULL);
        assert_eq!(read_answer(&bytes), Err(Malformed));
    }

    #[test]
    fn what_does_not_fit_is_not_written() {
        let mut room = [0u8; 8];
        assert!(write_answer(&mut room.as_mut_slice(), &Ok(values())).is_err());
        assert!(write_answer(&mut room.as_mut_slice(), &Ok(vec![json!(true)])).is_ok());
    }
}
