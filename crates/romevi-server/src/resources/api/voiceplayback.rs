// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `VoicePlayback` (`romevi-script/src/api/voiceplayback.lua`): a voice
//! recording of the resource's own played to players, through the voice relay
//! (`VoicePlayback.Play`). Each primitive gives a value, or nil and why.

use crate::app::Hub;
use crate::resources::recordings::{Shared, lock};
use crate::world::voice::playback::{Asked, Audience, DEFAULT_RANGE, volume_of};
use romevi_script::{
    Runtime,
    mlua::{self, IntoLuaMulti, Lua, Table},
};
use std::sync::Weak;

/// Gives every resource the runtime starts the playbacks' primitives, on the recordings in
/// `shared` and the server in `world`.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    shared: Shared,
    world: Option<Weak<Hub>>,
) {
    runtime.also_configure(move |name, lua| primitives(lua, name, &shared, world.as_ref()));
}

/// Who hears a playback, from a script's options: `players` (ids), else `x`, `y`, `z`, `range`
/// and `bucket`.
fn audience(options: &Table) -> mlua::Result<Result<Audience, String>> {
    if let Some(players) = options.get::<Option<Vec<u64>>>("players")? {
        return Ok(Ok(Audience::Players(players)));
    }
    let at: (Option<f32>, Option<f32>, Option<f32>) =
        (options.get("x")?, options.get("y")?, options.get("z")?);
    let (Some(x), Some(y), Some(z)) = at else {
        return Ok(Err("a playback needs players or a position".to_owned()));
    };
    let range: f32 = options
        .get::<Option<f32>>("range")?
        .unwrap_or(DEFAULT_RANGE);
    let bucket: u32 = options.get::<Option<u32>>("bucket")?.unwrap_or_default();
    Ok(Ok(Audience::Near {
        at: [x, y, z],
        range,
        bucket,
    }))
}

/// Adds `P.voicePlay(name, options)`, `P.voiceStopPlayback(id)` and `P.voicePlaying(id)` for
/// resource `resource`.
fn primitives(
    lua: &Lua,
    resource: &str,
    shared: &Shared,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let (owner, kept, hub) = (resource.to_owned(), shared.clone(), world.cloned());
    table.set(
        "voicePlay",
        lua.create_function(move |lua, (name, options): (String, Table)| {
            let file = match lock(&kept).shelf().voice_file(&owner, &name) {
                Ok(file) => file,
                Err(why) => return (mlua::Value::Nil, format!("{why:#}")).into_lua_multi(lua),
            };
            let audience = match audience(&options)? {
                Ok(audience) => audience,
                Err(why) => return (mlua::Value::Nil, why).into_lua_multi(lua),
            };
            let asked = Asked {
                resource: owner.clone(),
                file,
                audience,
                volume: volume_of(options.get::<Option<i64>>("volume")?),
                effect: options.get::<Option<String>>("effect")?,
                recordable: options
                    .get::<Option<bool>>("recordable")?
                    .unwrap_or_default(),
                from_seconds: options.get::<Option<f64>>("from")?.unwrap_or_default(),
            };
            let Some(server) = hub.as_ref().and_then(Weak::upgrade) else {
                return (mlua::Value::Nil, "the server is gone").into_lua_multi(lua);
            };
            match server.voice_play(asked) {
                Ok(id) => id.into_lua_multi(lua),
                Err(why) => (mlua::Value::Nil, why).into_lua_multi(lua),
            }
        })?,
    )?;
    let (owner, hub) = (resource.to_owned(), world.cloned());
    table.set(
        "voiceStopPlayback",
        lua.create_function(move |_, id: u64| {
            Ok(hub
                .as_ref()
                .and_then(Weak::upgrade)
                .is_some_and(|server| server.voice_stop_playback(&owner, id)))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voicePlaying",
        lua.create_function(move |_, id: u64| {
            Ok(hub
                .as_ref()
                .and_then(Weak::upgrade)
                .is_some_and(|server| server.voice_playing(id)))
        })?,
    )
}
