// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Blip` (`romevi-script/src/api/blip.lua`): blips made, changed, read
//! and deleted in the registry (`crate::world::marks`).

use std::time::Instant;

use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use serde::{Deserialize, Serialize};

use super::interaction::list;
use crate::resources::marks::{Primitives, answer, done};
use crate::world::marks::{
    Audience, Blip, BlipChange, NewBlip, Problem, Target, colour, colour_word,
};

/// What a blip is on, as `blip.lua` hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum TargetIn {
    Position([f32; 3]),
    Player(u64),
    Entity(u64),
}

/// A blip as `blip.lua` hands it over (`visibleTo` read apart: an empty list reads as a map).
#[derive(Deserialize)]
struct SpecIn {
    target: TargetIn,
    #[serde(default)]
    sprite: Option<u32>,
    scale: f32,
    #[serde(default)]
    radius: Option<f32>,
    #[serde(default)]
    flashing: bool,
    #[serde(default, rename = "everyZoom")]
    every_zoom: bool,
    #[serde(default)]
    label: Option<String>,
    /// A colour's word (`red`, `green`...).
    #[serde(default)]
    colour: Option<String>,
    #[serde(default)]
    bucket: Option<u32>,
}

/// A blip as `blip.lua` reads it back.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateOut {
    position: [f32; 3],
    // Each optional field is left out when there is none, so the class reads nil and not a null
    // value (which `GetVisibleTo` could not even walk).
    #[serde(skip_serializing_if = "Option::is_none")]
    sprite: Option<u32>,
    scale: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f32>,
    flashing: bool,
    every_zoom: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible_to: Option<Vec<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bucket: Option<u32>,
}

/// A place or what it follows; `Err` for a target that is no player or entity id.
fn target(target: TargetIn) -> Result<(Option<Target>, [f32; 3]), Problem> {
    match target {
        TargetIn::Position(at) => Ok((None, at)),
        TargetIn::Player(id) => Ok((Some(Target::Player(PlayerId::new(id))), [0.0; 3])),
        TargetIn::Entity(id) => EntityId::new(id)
            .map(|entity| (Some(Target::Entity(entity)), [0.0; 3]))
            .ok_or(Problem::Gone),
    }
}

/// Everyone (none, or `false`), or a list of player ids.
pub(super) fn audience(lua: &Lua, value: Value) -> mlua::Result<Audience> {
    Ok(match value {
        Value::Nil | Value::Boolean(false) => Audience::Everyone,
        value => Audience::Players(
            list::<u64>(lua, value)?
                .into_iter()
                .map(PlayerId::new)
                .collect(),
        ),
    })
}

/// The ids of an audience; none for everyone.
pub(super) fn audience_ids(audience: &Audience) -> Option<Vec<u64>> {
    match audience {
        Audience::Everyone => None,
        Audience::Players(players) => Some(players.iter().map(|p| p.get()).collect()),
    }
}

/// A colour's word as its hash; none stays none.
fn colour_of(word: Option<String>) -> Result<Option<u32>, Problem> {
    word.map(|word| colour(&word)).transpose()
}

/// A value that may be `false` for none.
fn maybe<T: for<'de> Deserialize<'de>>(lua: &Lua, value: Value) -> mlua::Result<Option<T>> {
    match value {
        Value::Nil | Value::Boolean(false) => Ok(None),
        value => romevi_script::from_lua(lua, value).map(Some),
    }
}

fn new_blip(lua: &Lua, spec: Table) -> mlua::Result<Result<NewBlip, Problem>> {
    let visible = audience(lua, spec.get::<Value>("visibleTo")?)?;
    spec.set("visibleTo", Value::Nil)?;
    let spec: SpecIn = romevi_script::from_lua(lua, Value::Table(spec))?;
    let colour = match colour_of(spec.colour) {
        Ok(colour) => colour,
        Err(why) => return Ok(Err(why)),
    };
    Ok(target(spec.target).map(|(target, position)| NewBlip {
        position,
        target,
        sprite: spec.sprite,
        scale: spec.scale,
        radius: spec.radius,
        flashing: spec.flashing,
        every_zoom: spec.every_zoom,
        label: spec.label,
        colour,
        audience: visible,
        bucket: spec.bucket,
    }))
}

fn change(lua: &Lua, key: &str, value: Value) -> mlua::Result<Result<BlipChange, Problem>> {
    Ok(Ok(match key {
        "position" => BlipChange::Position(romevi_script::from_lua(lua, value)?),
        "target" => match target(romevi_script::from_lua(lua, value)?) {
            Ok((Some(target), _)) => BlipChange::Target(target),
            Ok((None, at)) => BlipChange::Position(at),
            Err(why) => return Ok(Err(why)),
        },
        "sprite" => BlipChange::Sprite(maybe(lua, value)?),
        "scale" => BlipChange::Scale(romevi_script::from_lua(lua, value)?),
        "radius" => BlipChange::Radius(romevi_script::from_lua(lua, value)?),
        "flashing" => BlipChange::Flashing(romevi_script::from_lua(lua, value)?),
        "everyZoom" => BlipChange::EveryZoom(romevi_script::from_lua(lua, value)?),
        "label" => BlipChange::Label(maybe(lua, value)?),
        "colour" => match colour_of(maybe(lua, value)?) {
            Ok(colour) => BlipChange::Colour(colour),
            Err(why) => return Ok(Err(why)),
        },
        "visibleTo" => BlipChange::Audience(audience(lua, value)?),
        "bucket" => BlipChange::Bucket(maybe(lua, value)?),
        other => return Err(mlua::Error::runtime(format!("no blip field {other}"))),
    }))
}

fn state(blip: &Blip, position: [f32; 3]) -> StateOut {
    StateOut {
        position,
        sprite: blip.sprite,
        scale: blip.scale,
        radius: blip.radius,
        flashing: blip.flashing,
        every_zoom: blip.every_zoom,
        label: blip.label.clone(),
        colour: blip.colour.map(colour_word),
        visible_to: audience_ids(&blip.audience),
        bucket: blip.bucket,
    }
}

/// `Blip`'s primitives in `P.marks`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add("blipCreate", |lua, spec: Table, call| {
        let new = new_blip(lua, spec)?;
        Ok(answer(call.with(|marks, live| {
            marks.add_blip(live, call.resource, new?, Instant::now())
        })))
    })?;
    primitives.add(
        "blipSet",
        |lua, (id, key, value): (u32, String, Value), call| {
            let change = change(lua, &key, value)?;
            Ok(done(call.with(|marks, live| {
                marks.set_blip(live, call.resource, id, change?, Instant::now())
            })))
        },
    )?;
    primitives.add("blipState", |lua, id: u32, call| {
        let found = call.with(|marks, live| {
            let blip = marks.blip_of(call.resource, id)?;
            let position = marks.blip_position(live, id)?;
            Some(state(blip, position))
        });
        match found {
            Some(state) => lua.to_value(&state),
            None => Ok(Value::Nil),
        }
    })?;
    primitives.add("blipPosition", |_lua, id: u32, call| {
        Ok(call.with(|marks, live| {
            marks.blip_of(call.resource, id)?;
            marks.blip_position(live, id)
        }))
    })?;
    primitives.add("blipDelete", |_lua, id: u32, call| {
        Ok(call.with(|marks, live| marks.remove_blip(live, call.resource, id)))
    })
}
