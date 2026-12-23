// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a script gives for a native, checked and put in the wire's form.

use super::fill;
use super::hash::{joaat, model_key};
use super::kinds::{Kind, Native, Parameter, Pointee};
use romevi_session::native_args::{player_of, shared_entity};
use serde_json::{Value, json};

/// What a script gave for a model: a key (a whole number, all 64 bits) or a name, turned into
/// its key ([`model_key`]). `None` for anything else, and for an empty or overlong name.
pub fn model(value: &Value) -> Option<u64> {
    match value {
        Value::String(name) if !name.is_empty() && name.len() <= MAX_TEXT => Some(model_key(name)),
        Value::Number(_) => whole(value),
        _ => None,
    }
}

/// The longest string a native is handed.
pub const MAX_TEXT: usize = 4096;
/// Below this an `f64` holds every whole number exactly (2^53 is about 9.007e15).
const EXACT_INTEGERS: f64 = 9.0e15;
/// The length of a GUID's text: 16 bytes as hex.
const GUID_TEXT_LEN: usize = 32;
/// The most cells a `NativeOut` may ask for.
const MAX_OUT_CELLS: u64 = 32;

pub(super) fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::Bool(yes) => Some(u64::from(*yes)),
        Value::Number(number) => number
            .as_i64()
            .map(|n| n as u64)
            .or_else(|| number.as_u64())
            .or_else(|| {
                let float = number.as_f64()?;
                (float.fract() == 0.0 && float.abs() < EXACT_INTEGERS)
                    .then_some(float as i64 as u64)
            }),
        _ => None,
    }
}

pub(super) fn guid(value: &Value) -> Option<u128> {
    match value {
        Value::Null | Value::Bool(false) => Some(0),
        Value::Number(number) if number.as_i64() == Some(0) => Some(0),
        Value::String(text) if text.len() == GUID_TEXT_LEN => u128::from_str_radix(text, 16).ok(),
        _ => None,
    }
}

pub(super) fn vector(value: &Value) -> Option<[f32; 3]> {
    let part = |name: &str, index: usize| {
        value
            .get(name)
            .or_else(|| value.get(index))
            .and_then(Value::as_f64)
            .map(|v| v as f32)
    };
    Some([part("x", 0)?, part("y", 1)?, part("z", 2)?])
}

/// What an `{"out": …}` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Out {
    Kind(Pointee),
    /// The first cells as they are.
    Cells(usize),
}

pub(super) fn out(value: &Value, declared: Pointee) -> Result<Option<Out>, String> {
    let Some(wanted) = value.get("out") else {
        return Ok(value.is_null().then_some(Out::Kind(declared)));
    };
    Ok(Some(match wanted {
        Value::String(kind) => Out::Kind(match kind.as_str() {
            "int" | "hash" => Pointee::Int,
            "bool" => Pointee::Bool,
            "float" => Pointee::Float,
            "vector3" => Pointee::Vector,
            // A GUID is kept as an entity is: 16 bytes, a handle.
            "entity" | "guid" => Pointee::Guid,
            other => {
                return Err(format!(
                    "NativeOut('{other}'): int, bool, float, vector3, entity, guid or a number of cells"
                ));
            }
        }),
        Value::Number(cells) => match cells.as_u64() {
            Some(cells @ 1..=MAX_OUT_CELLS) => Out::Cells(cells as usize),
            _ => return Err("NativeOut(cells): 1 to 32 cells".into()),
        },
        _ => return Err("NativeOut takes a kind or a number of cells".into()),
    }))
}

pub(super) fn mistake(native: &Native, index: usize, expected: &str) -> String {
    let parameter = &native.parameters[index];
    format!(
        "{}: argument {} (`{} {}`) takes {expected}",
        native.name,
        index + 1,
        parameter.written,
        parameter.name
    )
}

/// Check what a script gave for `native` and put it in the wire's form, one value a parameter.
///
/// A script may write a `Vector3` as three numbers in a row, a `Hash` as its name and a model
/// key (a `Hash64 modelKey`) as the model's name.
/// Arguments left off the end are zero: `0`, `false`, no entity, the origin, an empty string,
/// and for a pointer parameter a buffer the game makes.
pub fn prepare(native: &Native, given: &[Value]) -> Result<Vec<Value>, String> {
    prepare_with(native, given, false)
}

/// [`prepare`] for the scripting API's `Native.<Domain>.<NAME>`: every parameter must be given
/// (a `Vector3` as a vector or as three numbers); one left off or one too many is a mistake.
pub fn prepare_exact(native: &Native, given: &[Value]) -> Result<Vec<Value>, String> {
    prepare_with(native, given, true)
}

fn prepare_with(native: &Native, given: &[Value], exact: bool) -> Result<Vec<Value>, String> {
    let count = || {
        format!(
            "{} takes {} arguments: {}",
            native.name,
            native.parameters.len(),
            native.signature()
        )
    };
    if let Some(refusal) = native.refusal() {
        return Err(refusal);
    }
    let mut given = given.iter().peekable();
    let mut args = Vec::with_capacity(native.parameters.len());
    for (index, parameter) in native.parameters.iter().enumerate() {
        let value = match (parameter.kind, given.peek()) {
            // x, y, z in a row.
            (Kind::Vector, Some(Value::Number(_))) => {
                let mut parts = [0.0f64; 3];
                for part in &mut parts {
                    *part = given
                        .next()
                        .and_then(Value::as_f64)
                        .ok_or_else(|| mistake(native, index, "x, y, z or a vector"))?;
                }
                json!({"x": parts[0], "y": parts[1], "z": parts[2]})
            }
            (_, None) if exact => return Err(count()),
            // Left off the end: each kind's zero.
            (kind, None) => match kind {
                Kind::Int | Kind::Int32 | Kind::Hash | Kind::Hash64 => json!(0),
                Kind::Bool => json!(false),
                Kind::Float => json!(0.0),
                Kind::Vector => json!({"x": 0.0, "y": 0.0, "z": 0.0}),
                Kind::Text | Kind::ScriptString => json!(""),
                Kind::Guid | Kind::Pointer(_) => Value::Null,
            },
            (_, Some(_)) => given.next().cloned().unwrap_or(Value::Null),
        };
        // The framework hands a few natives text there; a script's call says so at once.
        if exact && parameter.kind == Kind::Int && value.is_string() {
            return Err(super::given::no_text(native, index));
        }
        args.push(checked(native, index, parameter, value)?);
    }
    if given.next().is_some() {
        return Err(count());
    }
    super::limits::check(native, &args)?;
    Ok(args)
}

/// One argument checked against its parameter and put in the form the game's side reads.
fn checked(
    native: &Native,
    index: usize,
    parameter: &Parameter,
    value: Value,
) -> Result<Value, String> {
    Ok(match parameter.kind {
        Kind::Int | Kind::Int32 => match &value {
            // `Any` may be a float or a string: the game's scripts pass both in one cell.
            // A pool handle is a whole number only.
            Value::Number(number)
                if parameter.written == "Any"
                    && whole(&value).is_none()
                    && !native.takes_pool_handle(index) =>
            {
                json!(number.as_f64().unwrap_or(0.0))
            }
            Value::String(_) if parameter.written == "Any" && !native.takes_pool_handle(index) => {
                text(native, index, value)?
            }
            // A one-cell number is 32 bits: what is above them is not sent.
            _ => {
                json!(whole(&value).ok_or_else(|| mistake(native, index, "a whole number"))? as u32)
            }
        },
        // A model's name is turned into its key here; a number is the key itself.
        Kind::Hash64 if parameter.takes_model() => {
            json!(model(&value).ok_or_else(|| {
                mistake(native, index, "a model key (a number) or a model name")
            })? as i64)
        }
        Kind::Hash64 => json!(
            match value {
                Value::Number(_) => whole(&value),
                _ => None,
            }
            .ok_or_else(|| mistake(native, index, "a 64-bit key (a number)"))? as i64
        ),
        Kind::Bool => match &value {
            Value::Bool(_) => value,
            Value::Null => json!(false),
            _ => json!(whole(&value).ok_or_else(|| mistake(native, index, "true or false"))? != 0),
        },
        Kind::Float => json!(
            value
                .as_f64()
                .ok_or_else(|| mistake(native, index, "a number"))?
        ),
        Kind::Hash => match &value {
            Value::String(name) => json!(joaat(name)),
            _ => json!(
                whole(&value).ok_or_else(|| mistake(native, index, "a hash or a name"))? as u32
            ),
        },
        Kind::Guid => entity_argument(native, index, value)?,
        Kind::Vector => {
            let [x, y, z] =
                vector(&value).ok_or_else(|| mistake(native, index, "x, y, z or a vector"))?;
            json!({"x": x, "y": y, "z": z})
        }
        Kind::Text | Kind::ScriptString => text(native, index, value)?,
        Kind::Pointer(declared) => pointer(native, index, declared, value)?,
    })
}

/// What a pointer parameter takes, said when something else is given.
pub(super) const POINTER_TAKES: &str =
    "a Native.Struct, Native.Out(kind) or nil, never a string or an address";

/// A pointer argument: a struct, a GUID or a handle (put in the wire's form), `Native.Out` or
/// nil. Never a string: no pointer parameter of the table is read as characters (the game's
/// text parameters are `ScriptString`), so a string's bytes would only be read as the
/// buffer's fields, and a field the game follows as an address would be made of characters.
fn pointer(
    native: &Native,
    index: usize,
    declared: Pointee,
    value: Value,
) -> Result<Value, String> {
    if let Some(normalized) = fill::normalize(native, index, &value)? {
        return Ok(normalized);
    }
    out(&value, declared)?.ok_or_else(|| mistake(native, index, POINTER_TAKES))?;
    fill::plain_allowed(native, index)?;
    Ok(value)
}

/// An entity argument: a shared entity's id, a player, an entity a native gave, or nil.
fn entity_argument(native: &Native, index: usize, value: Value) -> Result<Value, String> {
    // A handle as both runtimes send it: its 32 hex digits.
    let value = match value {
        Value::Object(mut fields) if fields.len() == 1 && fields.contains_key(fill::HANDLE) => {
            fields.remove(fill::HANDLE).unwrap_or_default()
        }
        value => value,
    };
    Ok(match shared_entity(&value) {
        // A shared entity, by the server's id: the game has its own entity for it.
        Some(id) => json!({ "entity": id.get() }),
        // A player: their ped in the game that runs the call.
        None if player_of(&value).is_some() => value,
        None => {
            let guid = guid(&value).ok_or_else(|| {
                mistake(
                    native,
                    index,
                    "an entity a native gave you, a shared entity's id, or nil",
                )
            })?;
            if guid == 0 {
                Value::Null
            } else {
                json!(format!("{guid:032X}"))
            }
        }
    })
}

fn text(native: &Native, index: usize, value: Value) -> Result<Value, String> {
    match &value {
        Value::String(text) if text.len() <= MAX_TEXT && !text.contains('\0') => Ok(value),
        _ => Err(mistake(native, index, "a string of at most 4096 bytes")),
    }
}
