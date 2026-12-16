// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of `Server` (`api/server.lua`) that the runtime itself has.

use super::*;
use crate::runtime::{Outbound, Resource};
use mlua::{Function, LuaSerdeExt, Table, Value};
use std::sync::Arc;

/// Settings, permissions, files, commands, JSON and hashes.
pub(super) fn server(resource: &Resource, p: &Table, context: &Context) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let convars = Arc::clone(&context.convars);
    p.set(
        "setting",
        lua.create_function(move |_, name: String| {
            Ok(convars
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .get(&name)
                .cloned())
        })?,
    )?;
    let aces = Arc::clone(&context.aces);
    p.set(
        "allowed",
        lua.create_function(move |_, (principal, object): (String, String)| {
            if let Err(why) = crate::ace::check_principal(&principal) {
                return Ok((None, Some(why)));
            }
            if let Err(why) = crate::ace::check_object(&object) {
                return Ok((None, Some(why)));
            }
            let aces = aces
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            Ok((Some(aces.allowed(&[principal], &object)), None))
        })?,
    )?;
    let files = context.bundle.files.clone();
    p.set(
        "loadFile",
        lua.create_function(move |lua, path: String| {
            let path = path.trim_start_matches("./").replace('\\', "/");
            match files.get(&path) {
                Some(bytes) => Ok(Value::String(lua.create_string(bytes)?)),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    p.set(
        "registerCommand",
        lua.create_function(
            move |lua, (name, handler, restricted, spec): (String, Function, bool, Option<Table>)| {
                let name = name.trim_start_matches('/').to_owned();
                if name.is_empty()
                    || name.len() > 64
                    || name.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Ok((false, Some("a command name is one word of up to 64 bytes".to_owned())));
                }
                let spec = match spec {
                    None => None,
                    Some(table) => {
                        let spec: crate::CommandSpec = match lua.from_value(Value::Table(table)) {
                            Ok(spec) => spec,
                            Err(error) => {
                                return Ok((false, Some(format!("options: {}", crate::failure::message(&error)))));
                            }
                        };
                        if let Err(why) = spec.check() {
                            return Ok((false, Some(format!("{name}: {why}"))));
                        }
                        Some(spec)
                    }
                };
                let mut state = lock(&state)?;
                if state.commands.len() >= 64 && !state.commands.contains_key(&name) {
                    return Ok((false, Some("a resource has at most 64 commands".to_owned())));
                }
                state.hooked(&owner, crate::HookKind::Command, &name);
                match spec {
                    Some(spec) => state.specs.insert(name.clone(), spec),
                    None => state.specs.remove(&name),
                };
                state.commands.insert(name, (handler, restricted));
                Ok((true, None))
            },
        )?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    p.set(
        "reply",
        lua.create_function(move |_, (player, text): (u64, mlua::String)| {
            let text = text.to_string_lossy();
            let mut end = text.len().min(REPLY);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let mut state = lock(&state)?;
            if state.outgoing.len() >= 256 {
                return Ok(false);
            }
            state.outgoing.push_back(Outbound::Reply {
                resource: owner.clone(),
                player,
                text: text[..end].to_owned(),
            });
            Ok(true)
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    p.set(
        "runCommand",
        lua.create_function(move |_, line: String| {
            let line = line.trim().trim_start_matches('/');
            if line.is_empty() || line.len() > 1023 || line.chars().any(char::is_control) {
                return Ok((false, Some("one line of up to 1023 characters".to_owned())));
            }
            let mut state = lock(&state)?;
            if state.outgoing.len() >= 256 {
                return Ok((
                    false,
                    Some("too much is waiting to go out; run fewer at once".to_owned()),
                ));
            }
            state.outgoing.push_back(Outbound::Command {
                resource: owner.clone(),
                line: line.to_owned(),
                player: None,
            });
            Ok((true, None))
        })?,
    )?;
    pure(lua, p)
}
