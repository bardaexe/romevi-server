// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pluto's `string` functions that hold a C++ string, as ROME VI's own in Rust: `lower`, `upper`, `lstrip`, `rstrip`,
//! `strip`, `truncate`, `replace` and `formatint`, with Pluto's arguments and results.
//!
//! Pluto's own hold a C++ string while they work, and Pluto raises errors with `longjmp`, which
//! frees no C++ object: a failing call leaks that string on the C++ heap, outside the state's
//! memory limit, and a script could grow the server with it in a loop. These are plain Rust over
//! the bytes; every result is a Lua string, made inside the limit. Case is ASCII only, as Lua's
//! in the "C" locale. `replace` searches in time linear in its text, and charges the
//! bytes it goes through to the instruction budget, as the game's pattern functions do.
use super::pattern::Meter;
use memchr::memmem;
use mlua::{Lua, Value, Variadic};
use std::sync::{Arc, atomic::AtomicUsize};

/// What the `strip` family removes by default: Pluto's whitespace, the zero byte included.
const WHITESPACE: &[u8] = b" \n\r\t\x0b\0";
/// `formatint`'s defaults: the separator and the digits per group.
const SEPARATOR: &[u8] = b",";
const GROUP: i64 = 3;
/// The most bytes a `replace` result may have: no more than the state could hold.
const MAX_RESULT: usize = super::MEMORY_LIMIT;

/// Put these functions into the state's `string` table; `replace` charges `budget`.
pub(crate) fn install(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let string: mlua::Table = lua.globals().get("string")?;
    for (name, upper) in [("lower", false), ("upper", true)] {
        string.set(
            name,
            lua.create_function(move |lua, args: Variadic<Value>| case(lua, name, upper, &args))?,
        )?;
    }
    for (name, left, right) in [
        ("lstrip", true, false),
        ("rstrip", false, true),
        ("strip", true, true),
    ] {
        string.set(
            name,
            lua.create_function(move |lua, args: Variadic<Value>| {
                strip(lua, name, (left, right), &args)
            })?,
        )?;
    }
    string.set(
        "truncate",
        lua.create_function(|lua, args: Variadic<Value>| truncate(lua, &args))?,
    )?;
    let budget = Arc::clone(budget);
    string.set(
        "replace",
        lua.create_function(move |lua, args: Variadic<Value>| {
            replace(lua, &mut Meter::new(Arc::clone(&budget)), &args)
        })?,
    )?;
    string.set(
        "formatint",
        lua.create_function(|lua, args: Variadic<Value>| formatint(lua, &args))?,
    )
}

/// An error raised where Lua's `luaL_error` would raise it: at the calling script's line.
pub(crate) fn raise(lua: &Lua, message: impl std::fmt::Display) -> mlua::Error {
    let place = lua
        .inspect_stack(1, |debug| {
            let line = debug.current_line()?;
            let source = debug.source().short_src?.into_owned();
            Some(format!("{source}:{line}: "))
        })
        .flatten()
        .unwrap_or_default();
    mlua::Error::runtime(format!("{place}{message}"))
}

/// Lua's text for a value's type in an argument error.
fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Nil => "no value",
        other => other.type_name(),
    }
}

/// Argument `index` (from 1) as a string, numbers turned into text as Lua does
/// (`luaL_checklstring`).
pub(crate) fn check_string(
    lua: &Lua,
    (args, index, function): (&[Value], usize, &str),
) -> mlua::Result<Vec<u8>> {
    let value = args.get(index - 1).cloned().unwrap_or(Value::Nil);
    match &value {
        Value::String(_) | Value::Integer(_) | Value::Number(_) => {}
        other => {
            return Err(raise(
                lua,
                format!(
                    "bad argument #{index} to '{function}' (string expected, got {})",
                    type_name(other)
                ),
            ));
        }
    }
    let text = lua.coerce_string(value)?.expect("a string or a number");
    Ok(text.as_bytes().to_vec())
}

/// Argument `index` as a string, or `default` when it is absent or nil (`luaL_optlstring`).
fn opt_string(
    lua: &Lua,
    (args, index, function): (&[Value], usize, &str),
    default: &[u8],
) -> mlua::Result<Vec<u8>> {
    match args.get(index - 1) {
        None | Some(Value::Nil) => Ok(default.to_vec()),
        Some(_) => check_string(lua, (args, index, function)),
    }
}

/// Argument `index` as an integer (`luaL_checkinteger`): an integer, a float with an exact
/// integer value, or a string that reads as one.
fn check_integer(lua: &Lua, (args, index, function): (&[Value], usize, &str)) -> mlua::Result<i64> {
    let value = args.get(index - 1).cloned().unwrap_or(Value::Nil);
    let numeric = matches!(value, Value::Integer(_) | Value::Number(_))
        || lua.coerce_number(value.clone())?.is_some();
    if let Some(integer) = lua.coerce_integer(value.clone())? {
        return Ok(integer);
    }
    let problem = if numeric {
        "number has no integer representation".to_owned()
    } else {
        format!("number expected, got {}", type_name(&value))
    };
    Err(raise(
        lua,
        format!("bad argument #{index} to '{function}' ({problem})"),
    ))
}

/// Argument `index` as an integer, or `default` when it is absent or nil (`luaL_optinteger`).
fn opt_integer(
    lua: &Lua,
    (args, index, function): (&[Value], usize, &str),
    default: i64,
) -> mlua::Result<i64> {
    match args.get(index - 1) {
        None | Some(Value::Nil) => Ok(default),
        Some(_) => check_integer(lua, (args, index, function)),
    }
}

/// Argument `index` as `lua_tointeger` reads it: an integer, else 0.
fn to_integer(lua: &Lua, args: &[Value], index: usize) -> mlua::Result<i64> {
    let value = args.get(index - 1).cloned().unwrap_or(Value::Nil);
    Ok(lua.coerce_integer(value)?.unwrap_or(0))
}

fn text(lua: &Lua, bytes: &[u8]) -> mlua::Result<Value> {
    Ok(Value::String(lua.create_string(bytes)?))
}

/// `string.lower(s [, i])` and `string.upper(s [, i])`: the whole string, or only the byte at
/// position `i` (negative from the end). With a position, the text ends at its first zero byte,
/// as Pluto's does.
fn case(lua: &Lua, name: &str, upper: bool, args: &[Value]) -> mlua::Result<Value> {
    let mut subject = check_string(lua, (args, 1, name))?;
    let convert = |byte: u8| {
        if upper {
            byte.to_ascii_uppercase()
        } else {
            byte.to_ascii_lowercase()
        }
    };
    let position = to_integer(lua, args, 2)?;
    if position == 0 {
        subject.iter_mut().for_each(|byte| *byte = convert(*byte));
        return text(lua, &subject);
    }
    let length = subject.len() as i64;
    let index = if position < 0 {
        position + length
    } else {
        position - 1
    };
    if (0..length).contains(&index) {
        let at = index as usize;
        subject[at] = convert(subject[at]);
    }
    let end = subject
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(subject.len());
    text(lua, &subject[..end])
}

/// `string.lstrip`, `rstrip` and `strip(s [, chars])`: the bytes of `chars` (whitespace by
/// default) taken off the left, the right or both ends.
fn strip(
    lua: &Lua,
    name: &str,
    (left, right): (bool, bool),
    args: &[Value],
) -> mlua::Result<Value> {
    let subject = check_string(lua, (args, 1, name))?;
    let chars = opt_string(lua, (args, 2, name), WHITESPACE)?;
    let kept = |byte: &u8| !chars.contains(byte);
    let mut start = 0;
    let mut end = subject.len();
    if left {
        start = subject.iter().position(kept).unwrap_or(subject.len());
    }
    if right {
        end = subject.iter().rposition(kept).map_or(0, |last| last + 1);
    }
    text(lua, subject.get(start..end.max(start)).unwrap_or_default())
}

/// `string.truncate(s, length [, ellipsis])`: `s` cut to `length` bytes, its last three made
/// `...` when `ellipsis` is true and `length` is at least 3. A string of exactly `length` bytes
/// is returned as it was given.
fn truncate(lua: &Lua, args: &[Value]) -> mlua::Result<Value> {
    let mut subject = check_string(lua, (args, 1, "truncate"))?;
    let length = check_integer(lua, (args, 2, "truncate"))?;
    // Pluto reads the length as an unsigned size: a negative one is longer than any string.
    let wanted = usize::try_from(length).unwrap_or(usize::MAX);
    if subject.len() == wanted {
        return text(lua, &subject);
    }
    let ellipsis = args
        .get(2)
        .is_some_and(|value| !matches!(value, Value::Nil | Value::Boolean(false)));
    if subject.len() > wanted {
        subject.truncate(wanted);
        if ellipsis && wanted >= 3 {
            subject[wanted - 3..].copy_from_slice(b"...");
        }
    }
    text(lua, &subject)
}

/// `string.replace(s, old, new [, max])`: every `old` in `s` (or the first `max`) replaced by
/// `new`, as plain text, left to right.
fn replace(lua: &Lua, meter: &mut Meter, args: &[Value]) -> mlua::Result<Value> {
    let subject = check_string(lua, (args, 1, "replace"))?;
    let old = check_string(lua, (args, 2, "replace"))?;
    let new = check_string(lua, (args, 3, "replace"))?;
    let max = opt_integer(lua, (args, 4, "replace"), 0)?;
    if old.is_empty() {
        return Err(raise(
            lua,
            "argument 'original' for string.replace cannot be empty",
        ));
    }
    if max < 0 {
        return Err(raise(
            lua,
            "argument 'max_replace' for string.replace cannot be negative",
        ));
    }
    let mut out = Vec::with_capacity(subject.len());
    let (mut from, mut count) = (0, 0);
    let finder = memmem::Finder::new(&old);
    loop {
        let found = finder.find(&subject[from..]);
        let gone = found.map_or(subject.len() - from, |at| at + old.len());
        meter.searched(gone).map_err(|error| raise(lua, error))?;
        let Some(at) = found.map(|at| from + at) else {
            break;
        };
        if max != 0 && count == max {
            break;
        }
        count += 1;
        out.extend_from_slice(&subject[from..at]);
        out.extend_from_slice(&new);
        from = at + old.len();
        if out.len() > MAX_RESULT {
            return Err(mlua::Error::MemoryError("not enough memory".to_owned()));
        }
    }
    out.extend_from_slice(&subject[from..]);
    text(lua, &out)
}

/// `string.formatint(n [, sep [, group]])`: an integer (or a string of one, with an optional
/// sign) with `sep` between every `group` digits from the right.
fn formatint(lua: &Lua, args: &[Value]) -> mlua::Result<Value> {
    let value = args.first().cloned().unwrap_or(Value::Nil);
    if !matches!(
        value,
        Value::Integer(_) | Value::Number(_) | Value::String(_)
    ) {
        return Err(raise(
            lua,
            "argument 'integer' for string.formatint must be an integer or a string which represents an integer",
        ));
    }
    let mut digits = lua
        .coerce_string(value)?
        .expect("checked")
        .as_bytes()
        .to_vec();
    let mut signed = false;
    for &byte in &digits {
        let sign = (byte == b'-' || byte == b'+') && !signed;
        if sign {
            signed = true;
        } else if !byte.is_ascii_digit() {
            return Err(raise(
                lua,
                format!(
                    "argument 'integer' for string.formatint was a string, but does not represent a valid integer (bad character: '{}')",
                    char::from(byte)
                ),
            ));
        }
    }
    let separator = opt_string(lua, (args, 2, "formatint"), SEPARATOR)?;
    let group = opt_integer(lua, (args, 3, "formatint"), GROUP)?;
    if group == 0 {
        return Err(raise(
            lua,
            "argument 'group' for string.formatint must be larger than zero",
        ));
    }
    if separator.len() != 1 {
        return Err(raise(
            lua,
            "argument 'sep' for string.formatint must have a length of 1",
        ));
    }
    // Pluto reads the group as an unsigned size: a negative one groups nothing.
    let Ok(group) = usize::try_from(group) else {
        return text(lua, &digits);
    };
    let mut at = digits.len().checked_sub(group);
    while let Some(position) = at.filter(|position| *position > 0) {
        if !matches!(digits[position - 1], b'-' | b'+') {
            digits.insert(position, separator[0]);
        }
        at = position.checked_sub(group);
    }
    text(lua, &digits)
}

#[cfg(test)]
#[path = "strings_tests.rs"]
mod tests;
