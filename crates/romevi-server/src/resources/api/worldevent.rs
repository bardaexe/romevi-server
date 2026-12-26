// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `WorldEvent` (`romevi-script/src/api/worldevent.lua`): the game's own
//! street events as resources read them, their rules for them, and the hooks the events raise.

use std::sync::Weak;

use romevi_script::Runtime;
use romevi_script::mlua::{self, IntoLua, Lua};
use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::events::{EventView, Named};
use crate::config::EventZone;
use crate::world::rules::events::{ENDED, STARTED, TOOK_PART};

use super::entity::server;

/// The primitives of the `WorldEvent` class. The class checks its arguments; these trust them.
pub(in crate::resources) fn primitives(
    resource: &str,
    lua: &Lua,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let primitives = romevi_script::primitives(lua)?;
    let hub = world.clone();
    primitives.set(
        "worldEvents",
        lua.create_function(move |lua, ()| named(lua, server(&hub)?.running_events()))?,
    )?;
    primitives.set(
        "worldEventNames",
        lua.create_function(|lua, ()| {
            let names = lua.create_table()?;
            for (name, kind, available) in crate::app::events::names() {
                let one = lua.create_table()?;
                one.set("name", name)?;
                one.set("kind", kind)?;
                one.set("available", available)?;
                names.push(one)?;
            }
            Ok(names)
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "worldEvent",
        lua.create_function(move |lua, id: u32| {
            server(&hub)?
                .event_view(id)
                .map(|event| view(lua, &event))
                .transpose()
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "cancelWorldEvent",
        lua.create_function(move |_, id: u32| Ok(server(&hub)?.cancel_event(id)))?,
    )?;
    rules(resource, lua, &primitives, world)
}

/// A resource's own rules: events it keeps from starting, and its zones.
fn rules(
    resource: &str,
    lua: &Lua,
    primitives: &mlua::Table,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let (hub, owner) = (world.clone(), resource.to_owned());
    primitives.set(
        "worldEventAllowed",
        lua.create_function(move |_, (name, allowed): (String, bool)| {
            Ok(server(&hub)?.allow_event(&owner, &name, allowed))
        })?,
    )?;
    let (hub, owner) = (world.clone(), resource.to_owned());
    primitives.set(
        "addWorldEventZone",
        lua.create_function(
            move |_, (name, x, y, z, radius): (String, f32, f32, f32, f32)| {
                let zone = EventZone {
                    name,
                    centre: [x, y, z],
                    radius,
                };
                Ok(server(&hub)?.add_event_zone(&owner, zone) != crate::app::events::Added::Full)
            },
        )?,
    )?;
    let (hub, owner) = (world.clone(), resource.to_owned());
    primitives.set(
        "removeWorldEventZone",
        lua.create_function(move |_, name: String| {
            Ok(server(&hub)?.remove_event_zone(&owner, &name))
        })?,
    )?;
    Ok(())
}

/// Events as `{ id, name, kind }` each.
fn named(lua: &Lua, events: Vec<Named>) -> mlua::Result<mlua::Table> {
    let list = lua.create_table()?;
    for event in events {
        let one = lua.create_table()?;
        one.set("id", event.id)?;
        one.set("name", event.name)?;
        one.set("kind", event.kind)?;
        list.push(one)?;
    }
    Ok(list)
}

/// One running event as the class reads it.
fn view(lua: &Lua, event: &EventView) -> mlua::Result<mlua::Value> {
    let table = lua.create_table()?;
    table.set("host", event.host)?;
    table.set("bucket", event.bucket)?;
    table.set("position", event.position.to_vec())?;
    table.set("entities", event.entities.clone())?;
    table.set("players", event.players.clone())?;
    table.into_lua(lua)
}

/// The hooks the world's street events raise.
pub(in crate::resources) fn hooks(runtime: &mut Runtime, event: &Event) {
    let hook = match event.name.as_str() {
        STARTED => "WorldEvent.OnStarted",
        TOOK_PART => "WorldEvent.OnPlayerTookPart",
        ENDED => "WorldEvent.OnEnded",
        _ => return,
    };
    if runtime.listens_to(hook) {
        runtime.fire(hook, &event.args);
    }
}

/// `WorldEvent.OnStarting`: whether every handler lets `event` start in `player`'s game.
pub(in crate::resources) fn starting(runtime: &mut Runtime, event: &Named, player: u64) -> bool {
    let hook = "WorldEvent.OnStarting";
    !runtime.listens_to(hook) || runtime.fire(hook, &[described(event), json!(player)])
}

/// `WorldEvent.OnRewarding`: whether every handler lets `player` gain `amount` from `event`,
/// having gained `total` from it before.
pub(in crate::resources) fn rewarding(
    runtime: &mut Runtime,
    event: &Named,
    player: u64,
    (amount, total): (i64, i64),
) -> bool {
    let hook = "WorldEvent.OnRewarding";
    let reward = json!({ "amount": amount, "total": total });
    !runtime.listens_to(hook) || runtime.fire(hook, &[described(event), json!(player), reward])
}

/// An event as the class's hooks take it.
pub(in crate::resources) fn described(event: &Named) -> Value {
    json!({ "id": event.id, "name": event.name, "kind": event.kind })
}

#[cfg(test)]
mod tests;
