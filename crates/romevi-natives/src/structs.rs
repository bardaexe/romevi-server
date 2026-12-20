// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A struct's fields: what `Native.Struct`'s `Set` writes and `Get` reads, packed in the bytes a
//! native gets, little-endian as the game reads them. One implementation for the server, the
//! game's runtime and the call layer.

use serde_json::{Value, json};

/// The kinds of field a struct has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// 4 bytes, signed.
    Int,
    Float,
    /// 4 bytes, 0 or 1.
    Bool,
    Byte,
    /// 4 bytes: a name hash.
    Hash,
    Int64,
    /// Three floats: 12 bytes.
    Vector3,
    /// 16 bytes: an entity reference or a GUID.
    Entity,
    /// The text and a NUL.
    String,
}

/// The names a script writes, in the order the reference lists them.
pub const FIELDS: [(&str, Field); 9] = [
    ("int", Field::Int),
    ("float", Field::Float),
    ("bool", Field::Bool),
    ("byte", Field::Byte),
    ("hash", Field::Hash),
    ("int64", Field::Int64),
    ("vector3", Field::Vector3),
    ("entity", Field::Entity),
    ("string", Field::String),
];

/// The bytes of a 16-byte value (an entity reference or a GUID).
pub const GUID_BYTES: usize = 16;
const VECTOR_BYTES: usize = 12;
const WORD: usize = 4;
const QWORD: usize = 8;

impl Field {
    pub fn of(name: &str) -> Option<Self> {
        FIELDS
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, field)| *field)
    }

    /// The bytes it takes; a string's are its text's and the NUL.
    pub fn width(self, value: &Value) -> usize {
        match self {
            Self::Byte => 1,
            Self::Int | Self::Float | Self::Bool | Self::Hash => WORD,
            Self::Int64 => QWORD,
            Self::Vector3 => VECTOR_BYTES,
            Self::Entity => GUID_BYTES,
            Self::String => value.as_str().map_or(1, |text| text.len() + 1),
        }
    }
}

/// The names, for a message.
pub fn names() -> String {
    FIELDS.map(|(name, _)| name).join(", ")
}

fn whole(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().map(|n| n as i64))
        .or_else(|| super::prepare::whole(value).map(|n| n as i64))
}

/// The bytes of `value` as a `field`, or why it is not one. `value` is in the wire's form: a
/// hash a number, an entity 32 hex digits or null.
pub fn pack(field: Field, value: &Value) -> Result<Vec<u8>, String> {
    let wrong = |what: &str| format!("a {what}");
    Ok(match field {
        Field::Int | Field::Hash => (whole(value).ok_or_else(|| wrong("whole number"))? as u32)
            .to_le_bytes()
            .to_vec(),
        Field::Float => (value.as_f64().ok_or_else(|| wrong("number"))? as f32)
            .to_le_bytes()
            .to_vec(),
        Field::Bool => u32::from(match value {
            Value::Bool(yes) => *yes,
            _ => whole(value).ok_or_else(|| wrong("boolean"))? != 0,
        })
        .to_le_bytes()
        .to_vec(),
        Field::Byte => vec![whole(value).ok_or_else(|| wrong("whole number"))? as u8],
        Field::Int64 => whole(value)
            .ok_or_else(|| wrong("whole number"))?
            .to_le_bytes()
            .to_vec(),
        Field::Vector3 => {
            let [x, y, z] = super::prepare::vector(value).ok_or_else(|| wrong("vector"))?;
            [x, y, z]
                .iter()
                .flat_map(|part| part.to_le_bytes())
                .collect()
        }
        Field::Entity => super::prepare::guid(value)
            .ok_or_else(|| wrong("handle, an entity or nil"))?
            .to_le_bytes()
            .to_vec(),
        Field::String => {
            let text = value.as_str().ok_or_else(|| wrong("string"))?;
            if text.contains('\0') {
                return Err("a string without a NUL in it".into());
            }
            text.bytes().chain([0]).collect()
        }
    })
}

/// The value of the `field` at `offset` in `bytes`, or why there is none: a field past the end.
/// A string stops at its NUL or at the end, never past it; an entity of zeros is null.
pub fn unpack(bytes: &[u8], offset: usize, field: Field) -> Result<Value, String> {
    let rest = bytes
        .get(offset..)
        .filter(|rest| !rest.is_empty())
        .ok_or_else(|| {
            format!(
                "offset {offset:#x} is past the struct's {:#x} bytes",
                bytes.len()
            )
        })?;
    if field == Field::String {
        let text = rest.split(|byte| *byte == 0).next().unwrap_or_default();
        return Ok(json!(String::from_utf8_lossy(text)));
    }
    let width = field.width(&Value::Null);
    let raw = rest.get(..width).ok_or_else(|| {
        format!(
            "a {width}-byte field at {offset:#x} is past the struct's {:#x} bytes",
            bytes.len()
        )
    })?;
    let word = |at: usize| u32::from_le_bytes(raw[at..at + WORD].try_into().expect("4 bytes"));
    let float = |at: usize| f64::from(f32::from_bits(word(at)));
    Ok(match field {
        Field::Int => json!(word(0) as i32),
        Field::Hash => json!(word(0)),
        Field::Float => json!(float(0)),
        Field::Bool => json!(word(0) != 0),
        Field::Byte => json!(raw[0]),
        Field::Int64 => json!(i64::from_le_bytes(raw.try_into().expect("8 bytes"))),
        Field::Vector3 => json!({"x": float(0), "y": float(WORD), "z": float(2 * WORD)}),
        Field::Entity => match u128::from_le_bytes(raw.try_into().expect("16 bytes")) {
            0 => Value::Null,
            guid => json!(format!("{guid:032X}")),
        },
        Field::String => unreachable!("read above"),
    })
}

/// `Native.Struct`'s `Get`: the `kind` field at `offset` of a struct of `size` bytes whose bytes
/// are `hex` (none yet: zeros), or why there is none.
pub fn get(hex: Option<&str>, size: usize, offset: usize, kind: &str) -> Result<Value, String> {
    let field = Field::of(kind).ok_or_else(|| format!("the kind is one of {}", names()))?;
    let mut bytes = match hex {
        Some(hex) => from_hex(hex).ok_or("the struct's bytes are not hex")?,
        None => Vec::new(),
    };
    bytes.resize(size, 0);
    unpack(&bytes, offset, field)
}

/// Bytes as the wire writes them: two hex digits a byte.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// Hex back to bytes, or `None` for an odd length or a digit that is not one.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(field: Field, value: Value) -> Value {
        let packed = pack(field, &value).unwrap();
        assert_eq!(packed.len(), field.width(&value));
        // At odd offsets, ending at the struct's last byte, after bytes that are not zero.
        let mut read = Vec::new();
        for offset in [3, 0x1F - packed.len()] {
            let mut bytes = vec![0xAAu8; offset + packed.len()];
            bytes[offset..].copy_from_slice(&packed);
            read.push(unpack(&bytes, offset, field).unwrap());
        }
        assert_eq!(read[0], read[1]);
        read.remove(0)
    }

    #[test]
    fn every_kind_packs_and_unpacks() {
        assert_eq!(round_trip(Field::Int, json!(-5)), json!(-5));
        assert_eq!(round_trip(Field::Float, json!(2.5)), json!(2.5));
        assert_eq!(round_trip(Field::Bool, json!(true)), json!(true));
        assert_eq!(round_trip(Field::Byte, json!(0xFE)), json!(0xFE));
        assert_eq!(
            round_trip(Field::Hash, json!(0xD6B1_6E1Eu32)),
            json!(0xD6B1_6E1Eu32)
        );
        assert_eq!(round_trip(Field::Int64, json!(-2_i64)), json!(-2_i64));
        assert_eq!(
            round_trip(Field::Vector3, json!({"x": 1.0, "y": -2.0, "z": 3.5})),
            json!({"x": 1.0, "y": -2.0, "z": 3.5})
        );
        let guid = "000000000000000A000000000000000B";
        assert_eq!(round_trip(Field::Entity, json!(guid)), json!(guid));
        assert_eq!(round_trip(Field::Entity, Value::Null), Value::Null);
        assert_eq!(round_trip(Field::String, json!("hello")), json!("hello"));
        for (name, field) in FIELDS {
            assert_eq!(Field::of(name), Some(field));
        }
        assert_eq!(Field::of("long"), None);
    }

    #[test]
    fn an_entity_is_laid_out_as_the_game_reads_a_reference() {
        let packed = pack(Field::Entity, &json!("000000000000000A000000000000000B")).unwrap();
        assert_eq!(packed[..8], 0xBu64.to_le_bytes());
        assert_eq!(packed[8..], 0xAu64.to_le_bytes());
    }

    #[test]
    fn a_field_past_the_end_and_a_string_without_its_nul() {
        let bytes = [1, 2, 3, 4];
        assert!(unpack(&bytes, 1, Field::Int).is_err());
        assert!(unpack(&bytes, 4, Field::Byte).is_err());
        assert_eq!(unpack(&bytes, 3, Field::Byte).unwrap(), json!(4));
        // No NUL: the string ends with the struct, never past it.
        assert_eq!(unpack(b"abcd", 1, Field::String).unwrap(), json!("bcd"));
        assert_eq!(unpack(b"ab\0cd", 0, Field::String).unwrap(), json!("ab"));
        assert!(pack(Field::String, &json!("a\0b")).is_err());
        assert!(pack(Field::Int, &json!("x")).is_err());
        assert!(pack(Field::Entity, &json!(5)).is_err());
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(to_hex(&[0, 0xAB, 7]), "00AB07");
        assert_eq!(from_hex("00ab07").unwrap(), [0, 0xAB, 7]);
        assert!(from_hex("0").is_none() && from_hex("zz").is_none());
    }
}
