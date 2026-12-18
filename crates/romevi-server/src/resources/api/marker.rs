// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Marker` (`romevi-script/src/api/marker.lua`): markers made, changed,
//! read and deleted in the registry (`crate::world::marks`), and who is inside one.

use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};
use serde::{Deserialize, Serialize};

use super::blip::{audience, audience_ids};
use crate::resources::marks::{Primitives, answer, done};
use crate::world::marks::{Marker, MarkerChange, NewMarker, Problem, Shape};

/// The colours a marker takes: a script's word and the 32-bit hash of the game's own colour name
/// for it (`color_red`, `color_green`...), which the game's markers are drawn in. A colour of
/// one's own is not drawn by the game's markers.
const COLOURS: [(&str, u32); 5] = [
    ("red", 0x333F_C632),
    ("green", 0x30A7_7F66),
    ("blue", 0x20D8_288E),
    ("yellow", 0x9608_5F9C),
    ("white", 0x41DD_2EAF),
];

fn colour(word: &str) -> Result<u32, Problem> {
    COLOURS
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, hash)| *hash)
        .ok_or(Problem::State)
}

fn colour_word(hash: u32) -> &'static str {
    COLOURS
        .iter()
        .find(|(_, known)| *known == hash)
        .map_or("yellow", |(name, _)| name)
}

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
    let spec: SpecIn = lua.from_value(Value::Table(spec))?;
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
        "position" => MarkerChange::Position(lua.from_value(value)?),
        "radius" => MarkerChange::Radius(lua.from_value(value)?),
        "height" => MarkerChange::Height(lua.from_value(value)?),
        "rotation" => MarkerChange::Rotation(lua.from_value(value)?),
        "colour" => match colour(&lua.from_value::<String>(value)?) {
            Ok(hash) => MarkerChange::Colour(hash),
            Err(why) => return Ok(Err(why)),
        },
        "alpha" => MarkerChange::Alpha(lua.from_value(value)?),
        "visibleTo" => MarkerChange::Audience(audience(lua, value)?),
        "bucket" => MarkerChange::Bucket(match value {
            Value::Nil | Value::Boolean(false) => None,
            value => Some(lua.from_value(value)?),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_colour_is_the_game_s_own_colour_name() {
        for (word, hash) in COLOURS {
            assert_eq!(
                romevi_natives::joaat(&format!("color_{word}")),
                hash,
                "{word}"
            );
            assert_eq!(colour(word), Ok(hash));
            assert_eq!(colour_word(hash), word);
        }
        assert_eq!(colour("pink"), Err(Problem::State));
    }
}
