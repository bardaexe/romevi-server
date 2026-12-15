// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{ParamKind, Runtime};
use mlua::{Lua, MultiValue, Value};

/// A command's word as its handler gets it: converted to what its param declares (`spec.rs`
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

impl Runtime {
    pub fn command(&mut self, source: u64, raw: &str, authorized: bool) -> mlua::Result<()> {
        if raw.len() > 4096 {
            return Err(mlua::Error::runtime("command length limit"));
        }
        let line = raw.trim_start();
        let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let name = name.trim_start_matches('/');
        let mut quiet = None;
        for (owner, resource) in &self.resources {
            let (command, spec, players) = {
                let state = resource
                    .state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                (
                    state.commands.get(name).cloned(),
                    state.specs.get(name).cloned(),
                    state.players.iter().map(|p| p.id).collect::<Vec<_>>(),
                )
            };
            let Some((function, restricted)) = command else {
                continue;
            };
            if restricted && source != 0 && !authorized {
                return Err(mlua::Error::runtime("restricted command"));
            }
            // A described command gets its words checked, and its options apart.
            let parsed = match &spec {
                Some(spec) => spec
                    .parse(name, rest, |id| players.contains(&id))
                    .map_err(mlua::Error::runtime)?,
                None => crate::Parsed {
                    args: rest.split_whitespace().map(str::to_owned).collect(),
                    options: Default::default(),
                },
            };
            let lua = &resource.vm.lua;
            let options = lua.create_table()?;
            for (key, value) in parsed.options {
                match value {
                    Some(value) => options.set(key, value)?,
                    None => options.set(key, true)?,
                }
            }
            let args = lua.create_table()?;
            for (index, word) in parsed.args.into_iter().enumerate() {
                let kind = spec
                    .as_ref()
                    .and_then(|spec| spec.params.get(index))
                    .map(|param| param.kind);
                args.raw_set(index + 1, value(lua, kind, word)?)?;
            }
            // `Command.Register`'s handlers run as threads, and may wait.
            let thread = lua.create_thread(function)?;
            crate::classes::waitable(lua, &thread)?;
            let result = resource.vm.resume(
                &thread,
                MultiValue::from_vec(vec![
                    Value::Integer(i64::try_from(source).map_err(mlua::Error::external)?),
                    Value::Table(args),
                    Value::String(lua.create_string(raw)?),
                    Value::Table(options),
                ]),
            );
            let values = match result {
                // A handler that waited on a player who left ends quietly (1.8), also before
                // its first wait.
                Err(error) if error.to_string().contains(crate::failure::QUIET) => {
                    quiet = Some(format!("{owner}/{error}"));
                    break;
                }
                result => result?,
            };
            if thread.status() == mlua::ThreadStatus::Resumable {
                crate::classes::keep_waiting(&resource.state, thread, &values)?;
            }
            return Ok(());
        }
        if let Some(ended) = quiet {
            self.record(ended);
            return Ok(());
        }
        Err(mlua::Error::runtime("unknown command"))
    }
}

/// The usage text, when `error` refused a described command's words: fit to show the person.
pub fn refusal(error: &mlua::Error) -> Option<&str> {
    match error {
        mlua::Error::RuntimeError(text) if text.contains("usage: ") => Some(text),
        _ => None,
    }
}
