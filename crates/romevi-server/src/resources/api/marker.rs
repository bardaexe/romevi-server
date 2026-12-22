// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Marker` (`romevi-script/src/api/marker.lua`): markers made, changed,
//! read and deleted in the registry (`crate::world::marks`), and who is inside one.

use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};
use serde::{Deserialize, Serialize};

use super::blip::{audience, audience_ids};
use crate::resources::marks::{Primitives, answer, done};
use crate::world::marks::{Marker, MarkerChange, NewMarker, Problem, Shape, colour, colour_word};

/// A marker as `marker.lua` hands it over (`visibleTo` read apart).
#[derive(Deserialize)]
struct SpecIn {
    position: [f32; 3],
    shape: String,
    radius: f32,
    height: f32,
    rotation: [f32; 3],
    colour: String,
    alpha: f32,
    trigger: bool,
    #[serde(default)]
    bucket: Option<u32>,
}

/// A marker as `marker.lua` reads it back.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateOut {
    position: [f32; 3],
    shape: &'static str,
    radius: f32,
    height: f32,
    rotation: [f32; 3],
    colour: &'static str,
    alpha: f32,
    visible_to: Option<Vec<u64>>,
    bucket: Option<u32>,
}

fn new_marker(lua: &Lua, spec: Table) -> mlua::Result<Result<NewMarker, Problem>> {
    let visible = audience(lua, spec.get::<Value>("visibleTo")?)?;
    spec.set("visibleTo", Value::Nil)?;
    let spec: SpecIn = romevi_script::from_lua(lua, Value::Table(spec))?;
    let Some(shape) = Shape::parse(&spec.shape) else {
        return Ok(Err(Problem::State));
    };
    Ok(colour(&spec.colour).map(|colour| NewMarker {
        shape,
        position: spec.position,
        radius: spec.radius,
        height: spec.height,
        rotation: spec.rotation,
        colour,
        alpha: spec.alpha,
        trigger: spec.trigger,
        audience: visible,
        bucket: spec.bucket,
    }))
}

fn change(lua: &Lua, key: &str, value: Value) -> mlua::Result<Result<MarkerChange, Problem>> {
    Ok(Ok(match key {
        "position" => MarkerChange::Position(romevi_script::from_lua(lua, value)?),
        "radius" => MarkerChange::Radius(romevi_script::from_lua(lua, value)?),
        "height" => MarkerChange::Height(romevi_script::from_lua(lua, value)?),
        "rotation" => MarkerChange::Rotation(romevi_script::from_lua(lua, value)?),
        "colour" => match colour(&romevi_script::from_lua::<String>(lua, value)?) {
            Ok(hash) => MarkerChange::Colour(hash),
            Err(why) => return Ok(Err(why)),
        },
        "alpha" => MarkerChange::Alpha(romevi_script::from_lua(lua, value)?),
        "visibleTo" => MarkerChange::Audience(audience(lua, value)?),
        "bucket" => MarkerChange::Bucket(match value {
            Value::Nil | Value::Boolean(false) => None,
            value => Some(romevi_script::from_lua(lua, value)?),
        }),
        other => return Err(mlua::Error::runtime(format!("no marker field {other}"))),
    }))
}

fn state(marker: &Marker) -> StateOut {
    StateOut {
        position: marker.position,
        shape: marker.shape.word(),
        radius: marker.radius,
        height: marker.height,
        rotation: marker.rotation,
        colour: colour_word(marker.colour),
        alpha: marker.alpha,
        visible_to: audience_ids(&marker.audience),
        bucket: marker.bucket,
    }
}

/// `Marker`'s primitives in `P.marks`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add("markerCreate", |lua, spec: Table, call| {
        let new = new_marker(lua, spec)?;
        Ok(answer(
            call.with(|marks, _| marks.add_marker(call.resource, new?)),
        ))
    })?;
    primitives.add(
        "markerSet",
        |lua, (id, key, value): (u32, String, Value), call| {
            let change = change(lua, &key, value)?;
            Ok(done(call.with(|marks, _| {
                marks.set_marker(call.resource, id, change?)
            })))
        },
    )?;
    primitives.add("markerState", |lua, id: u32, call| {
        let found = call.with(|marks, _| marks.marker_of(call.resource, id).map(state));
        match found {
            Some(state) => lua.to_value(&state),
            None => Ok(Value::Nil),
        }
    })?;
    primitives.add("markerPlayers", |_lua, id: u32, call| {
        Ok(call.with(|marks, _| {
            marks
                .marker_players(call.resource, id)
                .map(|players| players.iter().map(|p| p.get()).collect::<Vec<u64>>())
        }))
    })?;
    primitives.add("markerDelete", |_lua, id: u32, call| {
        Ok(call.with(|marks, _| marks.remove_marker(call.resource, id)))
    })
}
