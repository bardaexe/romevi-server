// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The string functions themselves (`find`, `match`, `gmatch`, `gsub`) over the matcher: their
//! arguments and results as Lua has them.

use super::*;
use mlua::{Function, IntoLuaMulti, Lua, MultiValue, Value};
use std::sync::{Arc, atomic::AtomicUsize};

pub(super) fn to_value(lua: &Lua, src: &[u8], capture: Capture) -> mlua::Result<Value> {
    Ok(match capture {
        Capture::Text(start, len) => Value::String(lua.create_string(&src[start..start + len])?),
        Capture::Position(position) => Value::Integer(position as i64),
    })
}

pub(super) fn values(lua: &Lua, src: &[u8], captures: Vec<Capture>) -> mlua::Result<MultiValue> {
    captures
        .into_iter()
        .map(|capture| to_value(lua, src, capture))
        .collect()
}

/// Lua's `posrelatI`: a starting position, negative from the end, clipped to 1.
pub(super) fn start_at(position: i64, len: usize) -> usize {
    if position > 0 {
        position as usize
    } else if position == 0 || position < -(len as i64) {
        1
    } else {
        (len as i64 + position + 1) as usize
    }
}

pub(super) fn no_specials(pattern: &[u8]) -> bool {
    !pattern.iter().any(|c| SPECIALS.contains(c))
}

/// `pattern` as plain text in `src` from `from`.
pub(super) fn find_plain(
    meter: &mut Meter,
    src: &[u8],
    from: usize,
    pattern: &[u8],
) -> Step<Option<usize>> {
    Ok(search(meter, &src[from..], pattern)?.map(|at| from + at))
}

pub(super) fn failed(error: String) -> mlua::Error {
    mlua::Error::runtime(error)
}

/// `string.find` (`find` true) and `string.match`.
pub(super) fn find(
    lua: &Lua,
    meter: &mut Meter,
    (subject, pattern, init, plain, find): (&[u8], &[u8], Option<i64>, bool, bool),
) -> mlua::Result<MultiValue> {
    let len = subject.len();
    let init = start_at(init.unwrap_or(1), len) - 1;
    if init > len {
        return Ok(MultiValue::from_iter([Value::Nil]));
    }
    if find && (plain || no_specials(pattern)) {
        return match find_plain(meter, subject, init, pattern).map_err(failed)? {
            Some(at) => (at + 1, at + pattern.len()).into_lua_multi(lua),
            None => Ok(MultiValue::from_iter([Value::Nil])),
        };
    }
    let anchor = pattern.first() == Some(&b'^');
    let pattern = if anchor { &pattern[1..] } else { pattern };
    let mut state = State::new(subject, pattern, meter);
    let mut s1 = init;
    loop {
        state.reset();
        if let Some(end) = state.do_match(s1, 0).map_err(failed)? {
            return if find {
                let mut out = MultiValue::from_iter([
                    Value::Integer(s1 as i64 + 1),
                    Value::Integer(end as i64),
                ]);
                out.extend(values(lua, subject, state.captures(None).map_err(failed)?)?);
                Ok(out)
            } else {
                values(
                    lua,
                    subject,
                    state.captures(Some((s1, end))).map_err(failed)?,
                )
            };
        }
        if anchor || s1 >= len {
            break;
        }
        s1 += 1;
    }
    Ok(MultiValue::from_iter([Value::Nil]))
}

/// `%1` and the rest in a `gsub` replacement text.
pub(super) fn add_text(
    out: &mut Vec<u8>,
    state: &State<'_>,
    (s, e): (usize, usize),
    replacement: &[u8],
) -> Step<()> {
    let mut i = 0;
    while i < replacement.len() {
        let c = replacement[i];
        if c != ESC {
            out.push(c);
            i += 1;
            continue;
        }
        let next = replacement.get(i + 1).copied().unwrap_or(0);
        if next == ESC {
            out.push(ESC);
        } else if next == b'0' {
            out.extend_from_slice(&state.src[s..e]);
        } else if next.is_ascii_digit() {
            match state.one(usize::from(next - b'1'), s, e)? {
                Capture::Text(start, len) => out.extend_from_slice(&state.src[start..start + len]),
                Capture::Position(position) => {
                    out.extend_from_slice(position.to_string().as_bytes())
                }
            }
        } else {
            return Err("invalid use of '%' in replacement string".into());
        }
        i += 2;
    }
    Ok(())
}

/// The string functions of a sandbox whose patterns are metered: `budget` is its
/// instruction budget.
pub(crate) fn install(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let string: mlua::Table = lua.globals().get("string")?;
    install_find(lua, &string, budget)?;
    install_gmatch(lua, &string, budget)?;
    install_gsub(lua, &string, budget)
}

/// Pluto's `string.rfind(s, pattern [, init [, plain]])` on the metered matcher, in every
/// sandbox: the last match that starts before `init` (the end by default), its start and its end.
/// Pluto's searches forward again from each place, which takes time growing with the square of
/// the text inside one call; the last match is the first one found trying each place from the
/// end, and every step counts. As with Pluto's, a pattern with captures finds nothing.
pub(crate) fn install_rfind(lua: &Lua, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let string: mlua::Table = lua.globals().get("string")?;
    let budget = Arc::clone(budget);
    let find = move |_: &Lua,
                     (subject, pattern, init, plain): (
        mlua::String,
        mlua::String,
        Option<i64>,
        Option<bool>,
    )| {
        let subject = subject.as_bytes();
        let pattern = pattern.as_bytes();
        let init = init.map_or(subject.len(), |init| start_at(init, subject.len()) - 1);
        if init > subject.len() {
            return Ok((None, None));
        }
        let mut meter = Meter::new(Arc::clone(&budget));
        let plain = plain.unwrap_or(false) || no_specials(&pattern);
        let found = last_match(&mut meter, &subject, (&pattern, plain), init).map_err(failed)?;
        Ok(match found {
            Some((start, end)) => (Some(start + 1), Some(end)),
            None => (None, None),
        })
    };
    string.set("rfind", lua.create_function(find)?)
}

/// Where the last match of `pattern` that starts before `init` is, from and past its end.
fn last_match(
    meter: &mut Meter,
    subject: &[u8],
    (pattern, plain): (&[u8], bool),
    init: usize,
) -> Step<Option<(usize, usize)>> {
    let Some(highest) = init.checked_sub(1) else {
        return Ok(None);
    };
    if plain {
        if pattern.is_empty() {
            return Ok(Some((highest, highest)));
        }
        let until = subject.len().min(highest + pattern.len());
        let start = search_last(meter, &subject[..until], pattern)?;
        return Ok(start.map(|start| (start, start + pattern.len())));
    }
    let pattern = pattern.strip_prefix(b"^").unwrap_or(pattern);
    let mut state = State::new(subject, pattern, meter);
    for start in (0..init).rev() {
        state.reset();
        if let Some(end) = state.do_match(start, 0)?
            && state.captures(None)?.is_empty()
        {
            return Ok(Some((start, end)));
        }
    }
    Ok(None)
}

/// `string.find` and `string.match`.
fn install_find(lua: &Lua, string: &mlua::Table, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    for (name, is_find) in [("find", true), ("match", false)] {
        let budget = Arc::clone(budget);
        string.set(
            name,
            lua.create_function(
                move |lua,
                      (subject, pattern, init, plain): (
                    mlua::String,
                    mlua::String,
                    Option<i64>,
                    Option<Value>,
                )| {
                    let plain =
                        plain.is_some_and(|v| !matches!(v, Value::Nil | Value::Boolean(false)));
                    let mut meter = Meter::new(Arc::clone(&budget));
                    find(
                        lua,
                        &mut meter,
                        (
                            &subject.as_bytes(),
                            &pattern.as_bytes(),
                            init,
                            plain,
                            is_find,
                        ),
                    )
                },
            )?,
        )?;
    }
    Ok(())
}

/// `string.gmatch`.
fn install_gmatch(lua: &Lua, string: &mlua::Table, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let meter_budget = Arc::clone(budget);
    string.set(
        "gmatch",
        lua.create_function(
            move |lua, (subject, pattern, init): (mlua::String, mlua::String, Option<i64>)| {
                let len = subject.as_bytes().len();
                let mut init = start_at(init.unwrap_or(1), len) - 1;
                if init > len {
                    init = len + 1;
                }
                let budget = Arc::clone(&meter_budget);
                let (position, last) = (
                    std::sync::Mutex::new(init),
                    std::sync::Mutex::new(None::<usize>),
                );
                lua.create_function(move |lua, ()| {
                    let src = subject.as_bytes();
                    let pat = pattern.as_bytes();
                    let mut meter = Meter::new(Arc::clone(&budget));
                    let mut state = State::new(&src, &pat, &mut meter);
                    let mut position = position.lock().map_err(|e| failed(e.to_string()))?;
                    let mut last = last.lock().map_err(|e| failed(e.to_string()))?;
                    let mut at = *position;
                    while at <= src.len() {
                        state.reset();
                        if let Some(end) = state.do_match(at, 0).map_err(failed)?
                            && Some(end) != *last
                        {
                            *position = end;
                            *last = Some(end);
                            let captures = state.captures(Some((at, end))).map_err(failed)?;
                            return values(lua, &src, captures);
                        }
                        at += 1;
                    }
                    *position = at;
                    Ok(MultiValue::new())
                })
            },
        )?,
    )?;
    Ok(())
}

/// `string.gsub`.
fn install_gsub(lua: &Lua, string: &mlua::Table, budget: &Arc<AtomicUsize>) -> mlua::Result<()> {
    let budget = Arc::clone(budget);
    string.set(
        "gsub",
        lua.create_function(
            move |lua,
                  (subject, pattern, replacement, max): (
                mlua::String,
                mlua::String,
                Value,
                Option<i64>,
            )| gsub(lua, &budget, &subject, &replacement, (pattern, max)),
        )?,
    )
}

/// One `string.gsub` call: `subject` with the matches of `pattern` replaced, at most `max` of
/// them, and how many were.
fn gsub(
    lua: &Lua,
    budget: &Arc<AtomicUsize>,
    subject: &mlua::String,
    replacement: &Value,
    (pattern, max): (mlua::String, Option<i64>),
) -> mlua::Result<MultiValue> {
    let src = subject.as_bytes();
    let pat = pattern.as_bytes();
    let text = replacement_text(lua, replacement)?;
    let max = max.unwrap_or(src.len() as i64 + 1);
    let anchor = pat.first() == Some(&b'^');
    let pat: &[u8] = if anchor { &pat[1..] } else { &pat };
    let mut meter = Meter::new(Arc::clone(budget));
    let mut state = State::new(&src, pat, &mut meter);
    let mut out = Vec::new();
    let (mut s, mut count, mut changed, mut last) = (0usize, 0i64, false, None);
    while count < max {
        state.reset();
        let end = state.do_match(s, 0).map_err(failed)?;
        if let Some(end) = end.filter(|end| Some(*end) != last) {
            count += 1;
            changed |= match (&text, &replacement) {
                (Some(text), _) => {
                    add_text(&mut out, &state, (s, end), text).map_err(failed)?;
                    true
                }
                (None, Value::Function(function)) => {
                    let captures = state.captures(Some((s, end))).map_err(failed)?;
                    let value: Value = Function::call(function, values(lua, &src, captures)?)?;
                    add_value(lua, &mut out, &src[s..end], value)?
                }
                (None, Value::Table(table)) => {
                    let key = state.one(0, s, end).map_err(failed)?;
                    let value: Value = table.get(to_value(lua, &src, key)?)?;
                    add_value(lua, &mut out, &src[s..end], value)?
                }
                _ => unreachable!("the replacement's kind was checked"),
            };
            s = end;
            last = Some(end);
        } else if s < src.len() {
            state.meter.step().map_err(failed)?;
            out.push(src[s]);
            s += 1;
        } else {
            break;
        }
        if anchor {
            break;
        }
    }
    let result = if changed {
        out.extend_from_slice(&src[s..]);
        Value::String(lua.create_string(&out)?)
    } else {
        Value::String(subject.clone())
    };
    (result, count).into_lua_multi(lua)
}

/// What a `gsub` replacement is as text (a string or a number); `None` for a function or a
/// table, an error for anything else.
fn replacement_text(lua: &Lua, replacement: &Value) -> mlua::Result<Option<Vec<u8>>> {
    Ok(match replacement {
        Value::String(text) => Some(text.as_bytes().to_vec()),
        Value::Integer(_) | Value::Number(_) => lua
            .coerce_string(replacement.clone())?
            .map(|text| text.as_bytes().to_vec()),
        Value::Table(_) | Value::Function(_) => None,
        other => {
            return Err(failed(format!(
                "bad argument #3 to 'gsub' (string/function/table expected, got {})",
                other.type_name()
            )));
        }
    })
}

/// What a `gsub` function or table gave for a match: false or nil keeps the match.
pub(super) fn add_value(
    lua: &Lua,
    out: &mut Vec<u8>,
    matched: &[u8],
    value: Value,
) -> mlua::Result<bool> {
    match value {
        Value::Nil | Value::Boolean(false) => {
            out.extend_from_slice(matched);
            Ok(false)
        }
        Value::String(_) | Value::Integer(_) | Value::Number(_) => {
            if let Some(text) = lua.coerce_string(value)? {
                out.extend_from_slice(&text.as_bytes());
            }
            Ok(true)
        }
        other => Err(failed(format!(
            "invalid replacement value (a {})",
            other.type_name()
        ))),
    }
}
