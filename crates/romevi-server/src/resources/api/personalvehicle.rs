// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `PersonalVehicle` (`romevi-script/src/api/personalvehicle.lua`): the
//! players' own vehicles read and changed (`crate::app::personal_vehicles`), the calls put to
//! the resources, and the hooks.

use std::sync::Weak;

use romevi_script::Runtime;
use romevi_script::mlua::{self, Lua, LuaSerdeExt, SerializeOptions, Table, Value};
use romevi_session::PlayerId;
use serde_json::json;

use super::entity::{id_of, server, word};
use crate::app::Hub;
use crate::app::personal_vehicles::{Call, Change, Problem, Record, Spot, hook};
use crate::world::rules::vehicles::owners::lasting;

/// What the class listens to for the answer to a call it made.
const ANSWERED: &str = "romevi:personalVehicleAnswered";

/// A primitive's answer: what was made or found, or the word for why not.
type Made<T> = (Option<T>, Option<&'static str>);

/// The word of the API for `problem`.
fn why(problem: Problem) -> &'static str {
    match problem {
        Problem::Gone => "gone",
        Problem::Full => "full",
        Problem::ManyOut => "many-out",
        Problem::Destroyed => "destroyed",
        Problem::Occupied => "occupied",
        Problem::Out => "out",
        Problem::Taken => "taken",
        Problem::Street => "street",
        Problem::OwnerAway => "not-spawned",
        Problem::Refused => "refused",
        Problem::World(refusal) => word(refusal),
    }
}

fn made<T>(result: Result<T, Problem>) -> Made<T> {
    match result {
        Ok(value) => (Some(value), None),
        Err(problem) => (None, Some(why(problem))),
    }
}

/// The vehicle a script described. It is kept only when it is to be and its owner has an
/// account.
fn record(lua: &Lua, value: Value) -> mlua::Result<Record> {
    let mut record: Record = lua.from_value(value)?;
    record.kept &= lasting(&record.owner);
    Ok(record)
}

/// The primitives of the `PersonalVehicle` class. The class checks its arguments; these trust
/// their kinds, and the server checks the values again.
pub(in crate::resources) fn primitives(
    resource: &str,
    lua: &Lua,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let primitives = romevi_script::primitives(lua)?;
    reads(lua, &primitives, world)?;
    changes(lua, &primitives, world)?;
    movements(resource, lua, &primitives, world)
}

fn reads(lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "personalOwner",
        lua.create_function(move |_, player: u64| {
            let hub = server(&hub)?;
            Ok(hub.personal_owner(PlayerId::new(player)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalPlayer",
        lua.create_function(move |_, owner: String| {
            let player = server(&hub)?.world(|world| world.player_of_key(&owner));
            Ok(player.map(|player| player.get()))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalGet",
        lua.create_function(move |lua, id: u64| {
            let hub = server(&hub)?;
            let Some(record) = hub.personal_record(id) else {
                return Ok((None, None));
            };
            let options = SerializeOptions::new().serialize_none_to_null(false);
            let entity = hub.personal_entity(id).map(|entity| entity.get());
            Ok((Some(lua.to_value_with(&record, options)?), entity))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalList",
        lua.create_function(move |_, owner: Option<String>| {
            Ok(server(&hub)?.personal_list(owner.as_deref()))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalOf",
        lua.create_function(move |_, entity: i64| {
            let hub = server(&hub)?;
            Ok(id_of(entity).and_then(|entity| hub.personal_of_entity(entity)))
        })?,
    )
}

fn changes(lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "personalAdd",
        lua.create_function(move |lua, described: Value| {
            Ok(made(server(&hub)?.add_personal(record(lua, described)?)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalAddFrom",
        lua.create_function(move |lua, (entity, described): (i64, Value)| {
            let Some(entity) = id_of(entity) else {
                return Ok(made(Err(Problem::Gone)));
            };
            let record = record(lua, described)?;
            Ok(made(server(&hub)?.add_personal_from(entity, record)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalChange",
        lua.create_function(move |lua, (id, change): (u64, Value)| {
            let mut change: Change = lua.from_value(change)?;
            if let Change::Owner { owner, kept } = &mut change {
                *kept &= lasting(owner);
            }
            let changed = server(&hub)?.change_personal(id, change);
            Ok(made(changed.map(|()| true)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalRemove",
        lua.create_function(move |_, (id, leave_there): (u64, bool)| {
            let removed = server(&hub)?.remove_personal(id, leave_there);
            Ok(made(removed.map(|()| true)))
        })?,
    )
}

fn movements(resource: &str, lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, owner) = (world.clone(), resource.to_owned());
    primitives.set(
        "personalSpawn",
        lua.create_function(move |lua, (id, spot): (u64, Value)| {
            let spot: Spot = lua.from_value(spot)?;
            let out = server(&hub)?.take_out_personal(&owner, id, spot);
            Ok(made(out.map(|entity| entity.get())))
        })?,
    )?;
    let (hub, owner) = (world.clone(), resource.to_owned());
    primitives.set(
        "personalCall",
        lua.create_function(move |lua, (id, spot): (u64, Option<Value>)| {
            let spot: Option<Spot> = spot.map(|spot| lua.from_value(spot)).transpose()?;
            let call = Call {
                number: 0,
                vehicle: id,
                resource: owner.clone(),
                how: if spot.is_some() { "deliver" } else { "call" },
                spot,
            };
            Ok(made(server(&hub)?.call_personal(call)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "personalStore",
        lua.create_function(move |_, id: u64| {
            Ok(made(server(&hub)?.store_personal(id, "stored")))
        })?,
    )
}

/// Tells the hooks what happened, and puts the calls that wait to the resources: each may refuse
/// it, and it is carried out otherwise. Whether there was anything.
pub(in crate::resources) fn outgoing(runtime: &mut Runtime, world: Option<&Weak<Hub>>) -> bool {
    let Some(server) = world.and_then(Weak::upgrade) else {
        return false;
    };
    let calls = server.take_personal_calls();
    let asked = !calls.is_empty();
    for call in calls {
        let question = [json!(call.vehicle), json!(call.how)];
        let allowed = !runtime.listens_to(hook::CALLING) || runtime.fire(hook::CALLING, &question);
        let answer = if allowed {
            server.answer_personal_call(&call)
        } else {
            Err(Problem::Refused)
        };
        let (entity, problem) = made(answer.map(|entity| entity.get()));
        runtime.fire(
            ANSWERED,
            &[json!(call.number), json!(entity), json!(problem)],
        );
    }
    let told = server.take_personal_told();
    let any = asked || !told.is_empty();
    for one in told {
        if runtime.listens_to(one.hook) {
            runtime.fire(one.hook, &one.args);
        }
    }
    any
}

#[cfg(test)]
mod tests;
