use crate::Runtime;
use mlua::MultiValue;

impl Runtime {
    pub fn command(&mut self, source: u64, raw: &str, authorized: bool) -> mlua::Result<()> {
        if raw.len() > 4096 {
            return Err(mlua::Error::runtime("command length limit"));
        }
        let mut words = raw.split_whitespace();
        let name = words.next().unwrap_or_default().trim_start_matches('/');
        let words: Vec<_> = words.collect();
        let mut quiet = None;
        for (owner, resource) in &self.resources {
            let (command, spec, players, modern) = {
                let state = resource
                    .state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                (
                    state.commands.get(name).cloned(),
                    state.specs.get(name).cloned(),
                    state.players.iter().map(|p| p.id).collect::<Vec<_>>(),
                    state.modern.contains(name),
                )
            };
            if let Some((function, restricted)) = command {
                if restricted && source != 0 && !authorized {
                    return Err(mlua::Error::runtime("restricted command"));
                }
                // A described command gets its words checked, and its options apart.
                let parsed = match &spec {
                    Some(spec) => spec
                        .parse(name, &words, |id| players.contains(&id))
                        .map_err(mlua::Error::runtime)?,
                    None => crate::Parsed {
                        args: words.iter().map(|w| (*w).to_owned()).collect(),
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
                lua.globals().set("source", source)?;
                let thread = lua.create_thread(function)?;
                if modern {
                    crate::classes::waitable(lua, &thread)?;
                }
                let result = resource.vm.resume(
                    &thread,
                    MultiValue::from_vec(vec![
                        mlua::Value::Integer(i64::try_from(source).map_err(mlua::Error::external)?),
                        mlua::Value::Table(lua.create_sequence_from(parsed.args)?),
                        mlua::Value::String(lua.create_string(raw)?),
                        mlua::Value::Table(options),
                    ]),
                );
                lua.globals().set("source", 0)?;
                let values = match result {
                    // A handler that waited on a player who left ends quietly (1.8), also
                    // before its first wait.
                    Err(error) if modern && error.to_string().contains(crate::failure::QUIET) => {
                        quiet = Some(format!("{owner}/{error}"));
                        break;
                    }
                    result => result?,
                };
                if thread.status() == mlua::ThreadStatus::Resumable && modern {
                    // `Command.Register`'s handlers run as threads, and may wait.
                    crate::classes::keep_waiting(&resource.state, thread, &values)?;
                } else if thread.status() == mlua::ThreadStatus::Resumable {
                    return Err(mlua::Error::runtime(
                        "commands must schedule Wait in CreateThread",
                    ));
                }
                return Ok(());
            }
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
