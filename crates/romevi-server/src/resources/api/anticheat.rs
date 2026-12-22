// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `AntiCheat` and `Exemption` (`romevi-script/src/api/anticheat.lua`): the
//! flags and what makes them are `crate::app::guard`. A script reads a flag's category and
//! state, and nothing of why.
use std::sync::Weak;
use std::time::Duration;

use romevi_guard_api::signal::Level;
use romevi_script::{
    Runtime,
    mlua::{self, Lua, Table},
};
use serde_json::json;

use crate::app::Hub;
use crate::guard::flagged::Flagged;
use crate::guard::flags::{category_named, category_word};
use crate::guard::holds::What;

use super::entity::set;

/// Add the anti-cheat's primitives to `primitives`, for resource `name`.
pub(super) fn primitives(name: &str, lua: &Lua, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let primitives = romevi_script::primitives(lua)?;
    flags(lua, &primitives, world)?;
    reports(name, lua, &primitives, world)?;
    exemptions(name, lua, &primitives, world)
}

/// `AntiCheat.IsDetecting`, `GetFlags` and `Clear`.
fn flags(lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        primitives,
        "guardDetecting",
        lua.create_function(move |_, ()| {
            Ok(hub.upgrade().is_some_and(|hub| hub.guard.detecting()))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "guardFlags",
        lua.create_function(move |lua, player: u64| {
            let flags = hub
                .upgrade()
                .and_then(|hub| Some(hub.flags_of(hub.flagged_as(player)?)))
                .unwrap_or_default();
            let list = lua.create_table()?;
            for (category, state) in flags {
                list.set(category, state)?;
            }
            Ok(list)
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "guardClear",
        lua.create_function(move |_, (player, category): (u64, Option<String>)| {
            // A word that is no category clears nothing (the class refuses it first).
            let category = match category.as_deref().map(category_named) {
                Some(None) => return Ok(false),
                named => named.flatten(),
            };
            Ok(hub.upgrade().is_some_and(|hub| {
                hub.flagged_as(player)
                    .is_some_and(|who| hub.clear_flags(who, category) > 0)
            }))
        })?,
    )
}

/// `AntiCheat.Report`.
fn reports(name: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    type Said = (u64, String, String, Option<String>);
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "guardReport",
        lua.create_function(move |_, (player, name, level, details): Said| {
            let level = match level.as_str() {
                "note" => Level::Note,
                "strong" => Level::Strong,
                "proof" => Level::Proof,
                _ => Level::Suspicion,
            };
            let said = match hub.upgrade() {
                Some(hub) => {
                    hub.resource_signal(&resource, player, level, (&name, details.as_deref()))
                }
                None => Err("gone"),
            };
            Ok((said.is_ok(), said.err()))
        })?,
    )
}

/// `AntiCheat.Exempt`, `GetExemptions` and the `Exemption`'s own.
fn exemptions(name: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "guardExempt",
        lua.create_function(move |_, (player, what, ms): (u64, String, Option<u64>)| {
            let (Some(what), Some(hub)) = (What::named(&what), hub.upgrade()) else {
                return Ok((None, Some("gone")));
            };
            let lasts = ms.map(Duration::from_millis);
            Ok(match hub.exempt((player, what), Some(&resource), lasts) {
                Ok(id) => (Some(id), None),
                Err(why) => (None, Some(why)),
            })
        })?,
    )?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        primitives,
        "guardExemptionEnd",
        lua.create_function(move |_, id: u64| {
            Ok(hub
                .upgrade()
                .is_some_and(|hub| hub.end_exemption(id, &resource)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "guardExemptionActive",
        lua.create_function(move |_, id: u64| {
            Ok(hub.upgrade().is_some_and(|hub| hub.exemption_active(id)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        primitives,
        "guardExemptions",
        lua.create_function(move |lua, player: u64| {
            let list = lua.create_table()?;
            let active = hub.upgrade().map(|hub| hub.exemptions_of(player));
            for (id, what) in active.unwrap_or_default() {
                let exemption = lua.create_table()?;
                exemption.set("id", id)?;
                exemption.set("what", what)?;
                list.push(exemption)?;
            }
            Ok(list)
        })?,
    )
}

/// A flag rose: `AntiCheat.OnFlag`, with the player's id, the category and the state.
pub(in crate::resources) fn flagged(runtime: &mut Runtime, flagged: &Flagged) {
    const HOOK: &str = "AntiCheat.OnFlag";
    if runtime.listens_to(HOOK) {
        let category = category_word(flagged.category);
        let state = flagged.state.word();
        runtime.fire(HOOK, &[json!(flagged.seat), json!(category), json!(state)]);
    }
}

#[cfg(test)]
mod tests;
