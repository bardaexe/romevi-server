// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{ParamKind, Runtime};
use mlua::{Lua, MultiValue, Value};

pub(crate) mod spec;

/// A command's word as its handler gets it: converted to what its param declares (`command/spec.rs`
/// checked that it fits); a word past the params, or of an undescribed command, as written.
fn value(lua: &Lua, kind: Option<ParamKind>, word: String) -> mlua::Result<Value> {
    let number = |word: &str| -> Value {
        match word.parse::<i64>() {
            Ok(whole) => Value::Integer(whole),
            Err(_) => Value::Number(word.parse::<f64>().unwrap_or(f64::NAN)),
        }
    };
    Ok(match kind {
        Some(ParamKind::Number | ParamKind::Integer | ParamKind::Player) => number(&word),
        Some(ParamKind::Boolean) => Value::Boolean(matches!(
            word.to_ascii_lowercase().as_str(),
            "true" | "on" | "yes" | "1"
        )),
        _ => Value::String(lua.create_string(word)?),
    })
}
/// The longest command line taken.
const LINE: usize = 4096;

/// A command's first word, without its leading slashes, and the rest of the line after the
/// whitespace that ends it.
fn split(raw: &str) -> (&str, &str) {
    let line = raw.trim_start();
    let (word, rest) = match line.char_indices().find(|(_, c)| c.is_whitespace()) {
        Some((at, c)) => (&line[..at], &line[at + c.len_utf8()..]),
        None => (line, ""),
    };
    (word.trim_start_matches('/'), rest)
}

impl Runtime {
    /// Run the command line `raw` for `source`: 0 is the console (or a resource), any other a
    /// player, who runs a restricted command only when `authorized`. The first running resource,
    /// in name order, that registered the command handles it; its handler runs as a thread that
    /// may wait.
    pub fn command(&mut self, source: u64, raw: &str, authorized: bool) -> mlua::Result<()> {
        if raw.len() > LINE {
            return Err(mlua::Error::runtime("command length limit"));
        }
        let (name, rest) = split(raw);
        let found = self.resources.iter().find_map(|(owner, resource)| {
            let state = resource.state.lock().ok()?;
            let (handler, restricted) = state.commands.get(name)?.clone();
            let players: Vec<u64> = state.players.iter().map(|player| player.id).collect();
            Some((
                owner.clone(),
                handler,
                restricted,
                state.specs.get(name).cloned(),
                players,
            ))
        });
        let Some((owner, handler, restricted, spec, players)) = found else {
            return Err(mlua::Error::runtime("unknown command"));
        };
        if restricted && source != 0 && !authorized {
            return Err(mlua::Error::runtime("restricted command"));
        }
        let (words, given) = match &spec {
            Some(spec) => {
                let parsed = spec
                    .parse(name, rest, |id| players.contains(&id))
                    .map_err(mlua::Error::runtime)?;
                (parsed.args, parsed.options)
            }
            None => (
                rest.split_whitespace().map(str::to_owned).collect(),
                Default::default(),
            ),
        };
        let Some(resource) = self.resources.get(&owner) else {
            return Err(mlua::Error::runtime("unknown command"));
        };
        let lua = &resource.vm.lua;
        let (options, args) = arguments(lua, spec.as_ref(), words, given)?;
        let thread = lua.create_thread(handler)?;
        crate::classes::waitable(lua, &thread)?;
        let source = i64::try_from(source).map_err(mlua::Error::external)?;
        let call = MultiValue::from_vec(vec![
            Value::Integer(source),
            Value::Table(args),
            Value::String(lua.create_string(raw)?),
            Value::Table(options),
        ]);
        match resource.vm.resume(&thread, call) {
            Err(error) => {
                let text = error.to_string();
                if text.contains(crate::failure::QUIET) {
                    self.record(format!("{owner}/{text}"));
                    return Ok(());
                }
                Err(error)
            }
            Ok(values) if thread.status() == mlua::ThreadStatus::Resumable => {
                crate::classes::keep_waiting(&resource.state, thread, &values)
            }
            Ok(_) => Ok(()),
        }
    }
}

/// A command's options and words as the handler's tables, each word read as its parameter's
/// kind.
fn arguments(
    lua: &Lua,
    spec: Option<&crate::CommandSpec>,
    words: Vec<String>,
    given: std::collections::BTreeMap<String, Option<String>>,
) -> mlua::Result<(mlua::Table, mlua::Table)> {
    let options = lua.create_table()?;
    for (option, value) in given {
        match value {
            Some(value) => options.set(option, value)?,
            None => options.set(option, true)?,
        }
    }
    let args = lua.create_table()?;
    for (index, word) in words.into_iter().enumerate() {
        let kind = spec
            .and_then(|spec| spec.params.get(index))
            .map(|param| param.kind);
        args.raw_set(index + 1, value(lua, kind, word)?)?;
    }
    Ok((options, args))
}

/// The usage text, when `error` refused a described command's words: fit to show the person.
pub fn refusal(error: &mlua::Error) -> Option<&str> {
    match error {
        mlua::Error::RuntimeError(text) if text.contains("usage: ") => Some(text),
        _ => None,
    }
}
