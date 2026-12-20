// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource puts in a pointer parameter's buffer: a struct (`{"struct": …}`) or a GUID
//! (`{"guid": …}`), checked against the parameter's layout ([`Layout`]) the same way on the
//! server ([`normalize`], from `prepare`) and in the game ([`filled`], from `marshal`).
//!
//! The rules: a field lies inside the struct's size; a byte that is not zero lies where the
//! layout lets a resource fill (`in`), never in a pointer field or the class header; a class is
//! named only where the native switches on it, and is one of the hashes it takes; a GUID goes
//! only where the game reads one (`in` of 16 bytes or more).

use super::hash::joaat;
use super::kinds::{Native, Parameter};
use super::layout::{Class, Layout, OUT_BYTES};
use super::structs::{Field, GUID_BYTES, from_hex, names, pack, to_hex};
use romevi_session::native_args::{PLAYER, player_of, shared_entity};
use serde_json::{Map, Value, json};

/// The wire's key of a struct argument and of what comes back for it.
pub const STRUCT: &str = "struct";
/// The wire's key of a GUID argument.
pub const GUID: &str = "guid";
/// How both runtimes send a handle: `{"handle": "<32 hex digits>"}`.
pub const HANDLE: &str = "handle";
/// What stands for an entity the game has not resolved yet while the server checks a struct:
/// bytes that are not zero.
const UNRESOLVED: u8 = 0xFF;

/// A buffer's contents, laid out and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    /// What goes in the buffer from its first byte (at most [`OUT_BYTES`]).
    pub bytes: Vec<u8>,
    /// The struct's size, or 0 for a GUID (no result comes back).
    pub size: usize,
    /// The name hash of the class block, for a `class` layout.
    pub class: Option<u32>,
}

pub(crate) fn refuse(native: &Native, index: usize, what: impl std::fmt::Display) -> String {
    let parameter = &native.parameters[index];
    format!(
        "{}: argument {} (`{} {}`): {what}",
        native.name,
        index + 1,
        parameter.written,
        parameter.name
    )
}

fn layout_of(parameter: &Parameter) -> Layout {
    parameter.layout.clone().unwrap_or_default()
}

/// The GUID's 32 hex digits a value names: a handle (`{"handle": …}` or its hex), nil for none.
fn guid_text(value: &Value) -> Option<Value> {
    match value {
        Value::Object(fields) if fields.len() == 1 => guid_text(fields.get(HANDLE)?),
        _ => super::prepare::guid(value).map(|guid| json!(format!("{guid:032X}"))),
    }
}

/// An API object (`{"entity": id}`, `{"player": id}`): kept for the game to resolve.
fn api_object(value: &Value) -> bool {
    matches!(value, Value::Object(fields) if fields.len() == 1
        && (fields.contains_key("entity") && shared_entity(value).is_some()
            || fields.contains_key(PLAYER) && player_of(value).is_some()))
}

/// On the server: a struct, a GUID, a handle or an API object for pointer parameter `index`, in
/// the wire's form; `None` when `value` is none of these (a string or `{"out": …}`).
pub(crate) fn normalize(
    native: &Native,
    index: usize,
    value: &Value,
) -> Result<Option<Value>, String> {
    let Value::Object(fields) = value else {
        return Ok(None);
    };
    let layout = layout_of(&native.parameters[index]);
    if let Some(spec) = fields.get(STRUCT).filter(|_| fields.len() == 1) {
        let spec = spec
            .as_object()
            .ok_or_else(|| refuse(native, index, "a struct is {size, class?, bytes?, set?}"))?;
        let normalized = normalize_struct(native, index, spec)?;
        build(native, index, &layout, &normalized, true)?;
        return Ok(Some(json!({ STRUCT: normalized })));
    }
    let given = match fields.get(GUID).filter(|_| fields.len() == 1) {
        Some(inner) => inner,
        None if fields.contains_key(HANDLE) || api_object(value) => value,
        None => return Ok(None),
    };
    let guid = if api_object(given) {
        given.clone()
    } else {
        guid_text(given).ok_or_else(|| refuse(native, index, "a GUID is a handle a native gave"))?
    };
    guid_fits(native, index, &layout)?;
    Ok(Some(json!({ GUID: guid })))
}

/// Whether a plain buffer (`Native.Out` or nil) may go to pointer parameter `index`: not where
/// the native switches on a class the resource must name.
pub(crate) fn plain_allowed(native: &Native, index: usize) -> Result<(), String> {
    match native.parameters[index]
        .layout
        .as_ref()
        .and_then(|layout| layout.class.as_ref())
    {
        Some(Class::Hashes(_)) => Err(refuse(native, index, "takes a Native.Struct with a class")),
        _ => Ok(()),
    }
}

fn guid_fits(native: &Native, index: usize, layout: &Layout) -> Result<(), String> {
    if layout.fill < GUID_BYTES {
        return Err(refuse(
            native,
            index,
            "takes no handle: the game reads no GUID there (give Native.Out or a Native.Struct)",
        ));
    }
    Ok(())
}

/// A struct's fields with names hashed and handles as their hex, entities left to resolve.
fn normalize_struct(
    native: &Native,
    index: usize,
    spec: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    let mut normalized = spec.clone();
    if let Some(Value::String(name)) = spec.get("class") {
        normalized.insert("class".into(), json!(joaat(name)));
    }
    if let Some(set) = spec.get("set") {
        let set = set.as_array().ok_or_else(|| {
            refuse(
                native,
                index,
                "a struct's set is a list of {offset, kind, value}",
            )
        })?;
        let mut fields = Vec::with_capacity(set.len());
        for entry in set {
            let [offset, kind, value] = entry.as_array().map(Vec::as_slice).unwrap_or_default()
            else {
                return Err(refuse(
                    native,
                    index,
                    "a struct's field is {offset, kind, value}",
                ));
            };
            let value = match (kind.as_str().and_then(Field::of), value) {
                (Some(Field::Hash), Value::String(name)) => json!(joaat(name)),
                (Some(Field::Entity), value) if !api_object(value) => {
                    guid_text(value).unwrap_or_else(|| value.clone())
                }
                _ => value.clone(),
            };
            fields.push(json!([offset, kind, value]));
        }
        normalized.insert("set".into(), Value::Array(fields));
    }
    Ok(normalized)
}

/// In the game: the buffer's contents for a `{"struct"}` or `{"guid"}` argument, every entity
/// resolved; `None` for any other value.
pub(crate) fn filled(
    native: &Native,
    index: usize,
    value: &Value,
) -> Result<Option<Filled>, String> {
    let Value::Object(fields) = value else {
        return Ok(None);
    };
    if fields.len() != 1 {
        return Ok(None);
    }
    let layout = layout_of(&native.parameters[index]);
    if let Some(spec) = fields.get(STRUCT) {
        let spec = spec
            .as_object()
            .ok_or_else(|| refuse(native, index, "a struct is {size, class?, bytes?, set?}"))?;
        return build(native, index, &layout, spec, false).map(Some);
    }
    let Some(guid) = fields.get(GUID) else {
        return Ok(None);
    };
    guid_fits(native, index, &layout)?;
    let guid = match guid {
        Value::String(_) | Value::Null => super::prepare::guid(guid),
        _ => None,
    }
    .ok_or_else(|| refuse(native, index, "a GUID the game has not resolved"))?;
    Ok(Some(Filled {
        bytes: guid.to_le_bytes().to_vec(),
        size: 0,
        class: None,
    }))
}

/// The struct laid out and checked against `layout`. On the server (`unresolved`), an entity
/// still to be resolved counts as bytes that are not zero.
fn build(
    native: &Native,
    index: usize,
    layout: &Layout,
    spec: &Map<String, Value>,
    unresolved: bool,
) -> Result<Filled, String> {
    let fail = |what: String| refuse(native, index, what);
    let size = spec
        .get("size")
        .and_then(Value::as_u64)
        .filter(|size| (1..=OUT_BYTES as u64).contains(size))
        .ok_or_else(|| fail(format!("a struct's size is 1 to {OUT_BYTES} bytes")))?
        as usize;
    let class = class_of(layout, spec.get("class")).map_err(&fail)?;
    let mut bytes = match spec.get("bytes") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(hex)) => from_hex(hex)
            .filter(|bytes| bytes.len() <= size)
            .ok_or_else(|| fail(format!("a struct's bytes are at most {size} bytes in hex")))?,
        Some(_) => return Err(fail("a struct's bytes are hex".into())),
    };
    bytes.resize(size, 0);
    let set = match spec.get("set") {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(set)) => set,
        Some(_) => return Err(fail("a struct's set is a list".into())),
    };
    for entry in set {
        let (offset, field, packed) = field_of(entry, unresolved).map_err(&fail)?;
        if offset + packed.len() > size {
            return Err(fail(format!(
                "a {} field at {offset:#x} is past the struct's {size:#x} bytes",
                field_name(field)
            )));
        }
        bytes[offset..offset + packed.len()].copy_from_slice(&packed);
    }
    if let Some(at) = (0..size).find(|at| bytes[*at] != 0 && !layout.fillable(*at)) {
        return Err(fail(where_not(layout, at)));
    }
    Ok(Filled { bytes, size, class })
}

fn field_name(field: Field) -> &'static str {
    super::structs::FIELDS
        .iter()
        .find(|(_, known)| *known == field)
        .map_or("", |(name, _)| name)
}

/// Why byte `at` may not be filled.
fn where_not(layout: &Layout, at: usize) -> String {
    if layout.fill == 0 {
        return "the game only writes this struct: give Native.Struct with nothing set".into();
    }
    if at >= layout.fill {
        return format!(
            "a resource may fill the first {:#x} bytes, and byte {at:#x} is past them",
            layout.fill
        );
    }
    format!(
        "byte {at:#x} is in a pointer field or the class header{}, which stay empty",
        layout
            .pointers
            .iter()
            .map(|offset| format!(" ({offset:#x})"))
            .collect::<String>()
    )
}

fn class_of(layout: &Layout, given: Option<&Value>) -> Result<Option<u32>, String> {
    let given = given.filter(|value| !value.is_null());
    match (&layout.class, given) {
        (Some(Class::Hashes(hashes)), Some(value)) => {
            let hash = value
                .as_u64()
                .and_then(|hash| u32::try_from(hash).ok())
                .filter(|hash| hashes.contains(hash));
            let listed = hashes
                .iter()
                .map(|hash| format!("0x{hash:08X}"))
                .collect::<Vec<_>>();
            hash.map(Some)
                .ok_or_else(|| format!("the class is one of {}", listed.join(", ")))
        }
        (Some(Class::Hashes(hashes)), None) => Err(format!(
            "the struct needs a class, one of {}",
            hashes
                .iter()
                .map(|hash| format!("0x{hash:08X}"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        (_, Some(_)) => Err("this native takes no class: give Native.Struct(size) alone".into()),
        (_, None) => Ok(None),
    }
}

fn field_of(entry: &Value, unresolved: bool) -> Result<(usize, Field, Vec<u8>), String> {
    let [offset, kind, value] = entry.as_array().map(Vec::as_slice).unwrap_or_default() else {
        return Err("a struct's field is {offset, kind, value}".into());
    };
    let offset = offset
        .as_u64()
        .filter(|offset| *offset < OUT_BYTES as u64)
        .ok_or("a field's offset is a whole number from 0")? as usize;
    let field = kind
        .as_str()
        .and_then(Field::of)
        .ok_or_else(|| format!("a field's kind is one of {}", names()))?;
    let packed = if field == Field::Entity && api_object(value) {
        if !unresolved {
            return Err("an entity the game has not resolved".into());
        }
        vec![UNRESOLVED; GUID_BYTES]
    } else {
        pack(field, value).map_err(|what| format!("a {} field takes {what}", field_name(field)))?
    };
    Ok((offset, field, packed))
}

/// What comes back for a struct: its bytes in hex, the header and pointer fields zeroed.
pub(crate) fn returned(bytes: &[u8]) -> Value {
    json!({ STRUCT: to_hex(bytes) })
}
