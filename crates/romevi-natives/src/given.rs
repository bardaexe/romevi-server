// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource may give in a cell the game reads whole, whatever the table says of it.
//!
//! The table's types are read from the handlers one by one, and one can be wrong. These rules do
//! not depend on it: the game asks them of every call a resource makes ([`check`]), before the
//! handler runs, and never of the framework's own calls.
//!
//! - Text goes only where the table says text.
//! - A 64-bit key has to be one the game can have (the measure is in `given_tests.rs`). Every other
//!   64-bit value may be two numbers side by side, flags, an amount or a time: those
//!   ([`WIDE_NUMBERS`]) and a struct's bytes have a rule of their own ([`object_in`]).
//! - A handle is one the game or ROME VI gave out.
//! - A native that needs an object of the game's own scripts is refused ([`NEEDS_SCRIPT_OBJECT`]).

use super::fill;
use super::kinds::{Kind, Native};
use super::prepare::{guid, whole};
use super::returned_objects::RETURNS_OBJECT;
use super::script_objects::NEEDS_SCRIPT_OBJECT;
use super::structs::Field;
use super::wide_numbers::WIDE_NUMBERS;
use serde_json::Value;

/// The lowest address a Windows process can use, and the highest.
const LOWEST_ADDRESS: u64 = 0x1_0000;
const HIGHEST_ADDRESS: u64 = 0x7FFF_FFFF_FFFF;
/// The bytes of a cell, and how far apart a struct's fields can start.
const CELL: usize = size_of::<u64>();
const FIELD_STEP: usize = size_of::<u32>();
/// How a handle is written: 32 hex digits.
const HANDLE_DIGITS: usize = 32;

/// What the game knows of the values it is given.
pub trait Process {
    /// Whether the address is in memory the process uses.
    fn in_use(&self, address: u64) -> bool;
    /// Whether it is in the game's image, or in an object a native gave a resource.
    fn in_game(&self, address: u64) -> bool;
    /// Whether the game or ROME VI gave out this handle ([`suspicious`]).
    fn gave(&self, handle: u128) -> bool;
}

/// Whether a value can be an address of a process at all. Cheap: most values are none.
pub fn addressable(value: u64) -> bool {
    (LOWEST_ADDRESS..=HIGHEST_ADDRESS).contains(&value)
}

/// Whether `handle` has to be one that was given out.
pub fn suspicious(handle: u128, in_use: impl Fn(u64) -> bool) -> bool {
    [handle as u64, (handle >> u64::BITS) as u64]
        .into_iter()
        .any(|half| addressable(half) && in_use(half))
}

/// Refuse what `args` (as [`prepare`](crate::prepare) writes them, the entities resolved) may
/// not hold. An argument of the wrong kind is left to [`marshal`](crate::marshal).
pub fn check(native: &Native, args: &[Value], process: &impl Process) -> Result<(), String> {
    if NEEDS_SCRIPT_OBJECT
        .binary_search_by_key(&native.hash, |(hash, _)| *hash)
        .is_ok()
    {
        return Err(format!(
            "{}: it needs an object that only the game's own scripts have, so a resource cannot call it",
            native.name
        ));
    }
    let numbers = wide_numbers(native.name);
    for (index, (parameter, value)) in native.parameters.iter().zip(args).enumerate() {
        match (parameter.kind, value) {
            (Kind::Int, Value::String(_)) => return Err(no_text(native, index)),
            (Kind::Hash64, _) => {
                let Some(value) = whole(value).filter(|value| addressable(*value)) else {
                    continue;
                };
                if numbers.contains(&index) {
                    number(native, index, None, value, process)?;
                } else if process.in_use(value) {
                    return Err(refused(
                        native,
                        index,
                        None,
                        &format!("{value:#x} is no key of the game"),
                        "the number a native returned or the reference lists; for a model, its name",
                    ));
                }
            }
            (Kind::Guid, Value::String(_)) => handle(native, index, None, value, process)?,
            (Kind::Pointer(_), Value::Object(_)) => buffer(native, index, value, process)?,
            _ => {}
        }
    }
    Ok(())
}

/// Which parameters of the native hold numbers in a 64-bit cell.
fn wide_numbers(name: &str) -> &'static [usize] {
    WIDE_NUMBERS
        .binary_search_by_key(&name, |(native, _)| native)
        .map_or(&[], |at| WIDE_NUMBERS[at].1)
}

/// Text in a cell that takes a number.
pub(super) fn no_text(native: &Native, index: usize) -> String {
    refused(
        native,
        index,
        None,
        "it takes no text",
        "a number or true/false; where it means a name, the name's hash (Hash.Of('name'))",
    )
}

fn refused(
    native: &Native,
    index: usize,
    offset: Option<usize>,
    why: &str,
    instead: &str,
) -> String {
    let parameter = &native.parameters[index];
    let field = offset
        .map(|offset| format!(", its field at {offset:#x}"))
        .unwrap_or_default();
    format!(
        "{}: argument {} (`{} {}`{field}): {why}. Give it {instead}",
        native.name,
        index + 1,
        parameter.written,
        parameter.name
    )
}

/// A number, or two side by side.
fn number(
    native: &Native,
    index: usize,
    offset: Option<usize>,
    value: u64,
    process: &impl Process,
) -> Result<(), String> {
    if addressable(value) && process.in_game(value) {
        return Err(refused(
            native,
            index,
            offset,
            &format!("{value:#x} is not a value the native takes"),
            "the numbers the reference describes",
        ));
    }
    Ok(())
}

/// An entity's handle or another 16-byte id.
fn handle(
    native: &Native,
    index: usize,
    offset: Option<usize>,
    value: &Value,
    process: &impl Process,
) -> Result<(), String> {
    let Some(handle) = guid(value) else {
        return Ok(());
    };
    if suspicious(handle, |half| process.in_use(half)) && !process.gave(handle) {
        return Err(refused(
            native,
            index,
            offset,
            "this handle is none the game gave",
            "a handle a native returned in this player's game, or an API object (a Player, Ped, Vehicle or Object)",
        ));
    }
    Ok(())
}

/// What a resource put in a buffer: a handle, or a struct's fields.
fn buffer(
    native: &Native,
    index: usize,
    value: &Value,
    process: &impl Process,
) -> Result<(), String> {
    if let Some(guid) = value.get(fill::GUID) {
        return handle(native, index, None, guid, process);
    }
    let Some(spec) = value.get(fill::STRUCT) else {
        return Ok(());
    };
    for field in spec
        .get("set")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some([offset, kind, value]) = field.as_array().map(Vec::as_slice)
            && kind.as_str().and_then(Field::of) == Some(Field::Entity)
        {
            let offset = offset.as_u64().map(|offset| offset as usize);
            handle(native, index, offset, value, process)?;
        }
    }
    // Every place a 64-bit field can be, whatever kinds the resource set it with.
    let Some(filled) = fill::filled(native, index, value)? else {
        return Ok(());
    };
    for (offset, value) in words(&filled.bytes) {
        number(native, index, Some(offset), value, process)?;
    }
    Ok(())
}

/// Every 64-bit value a struct's bytes can be read as, with its offset.
fn words(bytes: &[u8]) -> impl Iterator<Item = (usize, u64)> + '_ {
    bytes
        .windows(CELL)
        .enumerate()
        .step_by(FIELD_STEP)
        .map(|(at, window)| (at, u64::from_le_bytes(window.try_into().expect("a cell"))))
}

/// Every handle among what a native gave a resource.
pub fn handles_in(results: &[Value]) -> impl Iterator<Item = u128> + '_ {
    results
        .iter()
        .filter(|result| {
            result
                .as_str()
                .is_some_and(|text| text.len() == HANDLE_DIGITS)
        })
        .filter_map(guid)
}

/// The place of the object `native` gave a resource, for one that gives objects
/// ([`RETURNS_OBJECT`]). Another's result is a number.
pub fn object_in(native: &Native, results: &[Value]) -> Option<u64> {
    RETURNS_OBJECT.binary_search(&native.name).ok()?;
    let place = whole(results.first()?)?;
    (addressable(place) && place.is_multiple_of(CELL as u64)).then_some(place)
}
