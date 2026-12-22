// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of `Server` (`api/server.lua`) that the runtime itself has.

use super::*;
use crate::runtime::{Outbound, Resource};
use mlua::{Function, LuaSerdeExt, Table, Value};
use std::sync::Arc;

/// The longest name of a command.
const MAX_COMMAND_NAME: usize = 64;
/// The most commands one resource has.
const MAX_COMMANDS: usize = 64;
/// The longest command line a resource runs or a player is made to type.
pub(super) const MAX_COMMAND_LINE: usize = 1023;

/// Settings, permissions, files, commands, JSON and hashes.
pub(super) fn server(
    resource: &Resource,
    primitives: &Table,
    context: &Context,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    settings_and_files(resource, primitives, context)?;
    identifier_checks(resource, primitives, context)?;
    register_command(resource, primitives, context)?;
    replies(resource, primitives, context)?;
    pure(lua, primitives)
}

/// `setting`, `allowed` and `loadFile`.
fn settings_and_files(
    resource: &Resource,
    primitives: &Table,
    context: &Context,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let convars = Arc::clone(&context.convars);
    primitives.set(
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
    primitives.set(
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
    primitives.set(
        "loadFile",
        lua.create_function(move |lua, path: String| {
            let path = path.trim_start_matches("./").replace('\\', "/");
            match files.get(&path) {
                Some(bytes) => Ok(Value::String(lua.create_string(bytes)?)),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    Ok(())
}

/// `identifiersAllowed(identifiers, object)` (true, or false and why when the object is not one)
/// and `identifiersAdmin(identifiers)`: what the ACE lists say of someone known by their
/// identifiers alone, such as a player who is still connecting. Their principals together, as
/// a player's are: a deny on any of them wins.
fn identifier_checks(
    resource: &Resource,
    primitives: &Table,
    context: &Context,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let aces = Arc::clone(&context.aces);
    primitives.set(
        "identifiersAllowed",
        lua.create_function(move |_, (identifiers, object): (Vec<String>, String)| {
            if let Err(why) = crate::ace::check_object(&object) {
                return Ok((None, Some(why)));
            }
            let principals = crate::ace::identifier_principals(&identifiers);
            let aces = aces
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            Ok((Some(aces.allowed(&principals, &object)), None))
        })?,
    )?;
    let aces = Arc::clone(&context.aces);
    primitives.set(
        "identifiersAdmin",
        lua.create_function(move |_, identifiers: Vec<String>| {
            let principals = crate::ace::identifier_principals(&identifiers);
            let aces = aces
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            Ok(aces.member(&principals, crate::ace::ADMINS))
        })?,
    )
}

/// `registerCommand`.
fn register_command(
    resource: &Resource,
    primitives: &Table,
    context: &Context,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    primitives.set(
        "registerCommand",
        lua.create_function(
            move |lua, (name, handler, restricted, spec): (String, Function, bool, Option<Table>)| {
                let name = name.trim_start_matches('/').to_owned();
                if name.is_empty()
                    || name.len() > MAX_COMMAND_NAME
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
                if state.commands.len() >= MAX_COMMANDS && !state.commands.contains_key(&name) {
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
    Ok(())
}

/// `reply` and `runCommand`.
fn replies(resource: &Resource, primitives: &Table, context: &Context) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let (state, owner) = (Arc::clone(&resource.state), context.name.to_owned());
    primitives.set(
        "reply",
        lua.create_function(move |_, (player, text): (u64, mlua::String)| {
            let text = text.to_string_lossy();
            let mut end = text.len().min(REPLY);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let mut state = lock(&state)?;
            if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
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
    primitives.set(
        "runCommand",
        lua.create_function(move |_, line: String| {
            let line = line.trim().trim_start_matches('/');
            if line.is_empty()
                || line.len() > MAX_COMMAND_LINE
                || line.chars().any(char::is_control)
            {
                return Ok((false, Some("one line of up to 1023 characters".to_owned())));
            }
            let mut state = lock(&state)?;
            if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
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
    Ok(())
}
