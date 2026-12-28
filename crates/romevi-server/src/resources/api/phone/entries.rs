// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of the phone's entries, own apps and owner
//! (`romevi-script/src/api/phoneentries.lua`): `P.phone.addEntry(player, app, spec)`,
//! `setEntry(token, spec)`, `removeEntry(token)`, `addLine(token, line)`,
//! `allowEntry(token, seen, options)`, `askEntries(player, app)`, `tellApp(player, app, what, ...)`,
//! `stockTitle(player, word, title?)`, `entryApps()` and `owner(player, owner?)`. An app is a
//! stock app's word or an app's number.

use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::phone::Target;
use romevi_session::phone::apps::Tell;

use super::{Context, done};
use crate::world::phone::{ENTRY_APPS, EntrySpec, INVALID, Line, OwnerSpec};

/// The app a script means: a stock app's word, or an app's number.
fn app(value: &Value) -> mlua::Result<Target> {
    match value {
        Value::String(word) => Ok(Target::Stock(word.to_str()?.to_string())),
        Value::Integer(id) => u32::try_from(*id)
            .map(Target::App)
            .map_err(|_| mlua::Error::runtime("not an app's number")),
        _ => Err(mlua::Error::runtime("an app is a word or a number")),
    }
}

pub(super) fn primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(
        lua,
        table,
        "addEntry",
        |lua, (player, target, spec): (u64, Value, Value), c| {
            let (target, on) = (app(&target)?, c.on(player));
            let spec: EntrySpec = romevi_script::from_lua(lua, spec)?;
            let added = c
                .registry()
                .add_entry(on, player, &c.resource, target, spec);
            Ok(match added {
                Ok(token) => (Some(token), None),
                Err(why) => (None, Some(why)),
            })
        },
    )?;
    context.add(
        lua,
        table,
        "setEntry",
        |lua, (token, spec): (u32, Value), c| {
            let spec: EntrySpec = romevi_script::from_lua(lua, spec)?;
            Ok(done(c.registry().set_entry(&c.resource, token, spec)))
        },
    )?;
    context.add(lua, table, "removeEntry", |_, token: u32, c| {
        Ok(c.registry().remove_entry(&c.resource, token))
    })?;
    context.add(
        lua,
        table,
        "addLine",
        |lua, (token, line): (u32, Value), c| {
            let line: Line = romevi_script::from_lua(lua, line)?;
            Ok(done(c.registry().add_line(&c.resource, token, line)))
        },
    )?;
    context.add(
        lua,
        table,
        "allowEntry",
        |_, (token, seen, options): (u32, bool, Vec<bool>), c| {
            c.registry().allow_entry(&c.resource, token, seen, options);
            Ok(())
        },
    )?;
    context.add(
        lua,
        table,
        "askEntries",
        |_, (player, target): (u64, Value), c| {
            c.registry().ask_entries(player, app(&target)?);
            Ok(())
        },
    )?;
    context.add(lua, table, "entryApps", |_, (): (), _| {
        Ok(ENTRY_APPS.to_vec())
    })
}

/// The apps told something, the titles of the lists in stock apps' places, and the phone's owner.
pub(super) fn app_primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(
        lua,
        table,
        "tellApp",
        |lua, (player, target, what, first, second): (u64, Value, String, Value, Value), c| {
            let target = app(&target)?;
            let data = match what.as_str() {
                "message" => romevi_script::from_lua(lua, first.clone())?,
                _ => serde_json::Value::Null,
            };
            let on = |value: &Value| matches!(value, Value::Boolean(true));
            let tell = |app: u32| match what.as_str() {
                "open" => Tell::Open(app),
                "focus" => Tell::Focus {
                    app,
                    focus: on(&first),
                    cursor: on(&second),
                },
                "message" => Tell::Message { app, data },
                _ => Tell::Close(app),
            };
            let told = c.registry().tell_app(player, &c.resource, &target, tell);
            Ok(done(told))
        },
    )?;
    context.add(
        lua,
        table,
        "stockTitle",
        |_, (player, word, title): (u64, String, Option<String>), c| {
            if !ENTRY_APPS.contains(&word.as_str()) {
                return Ok((false, Some(INVALID)));
            }
            Ok(done(c.registry().set_stock_title(
                player,
                &c.resource,
                &word,
                title,
            )))
        },
    )?;
    context.add(
        lua,
        table,
        "owner",
        |lua, (player, owner): (u64, Value), c| {
            let owner = match owner {
                Value::Nil => None,
                owner => Some(romevi_script::from_lua::<OwnerSpec>(lua, owner)?),
            };
            Ok(done(c.registry().set_owner(player, &c.resource, owner)))
        },
    )
}
