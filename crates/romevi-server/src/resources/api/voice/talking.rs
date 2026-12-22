// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Voice`'s primitives on who is talking and on how loud each listener hears each channel
//! (`resources/api/voice.rs` lists them); each answers nil while the server has no voice.
use super::{player, with};
use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use std::sync::Weak;

pub(super) fn primitives(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    talking(lua, table, world)?;
    channel_volumes(lua, table, world)
}

fn talking(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceTalking",
        lua.create_function(move |_, id: i64| {
            Ok(with(hub.as_ref(), |talk| talk.is_talking(player(id))))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceTalkers",
        lua.create_function(move |_, ()| Ok(with(hub.as_ref(), |talk| talk.talking())))?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceHeardChannels",
        lua.create_function(move |_, id: i64| {
            Ok(with(hub.as_ref(), |talk| {
                talk.heard_channels(player(id))
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<String>>()
            }))
        })?,
    )?;
    Ok(())
}

fn channel_volumes(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetChannelVolume",
        lua.create_function(move |_, (listener, channel, percent): (i64, String, i64)| {
            let Ok(percent) = u8::try_from(percent) else {
                return Ok(Some(false));
            };
            Ok(with(hub.as_ref(), |talk| {
                talk.set_channel_volume(player(listener), &channel, percent)
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceChannelVolume",
        lua.create_function(move |_, (listener, channel): (i64, String)| {
            Ok(with(hub.as_ref(), |talk| {
                talk.channel_volume(player(listener), &channel)
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceChannelVolumes",
        lua.create_function(move |lua, listener: i64| {
            let volumes = with(hub.as_ref(), |talk| {
                talk.channel_volumes(player(listener))
                    .into_iter()
                    .map(|(name, percent)| (name.to_owned(), percent))
                    .collect::<Vec<(String, u8)>>()
            });
            let Some(volumes) = volumes else {
                return Ok(None);
            };
            let table = lua.create_table()?;
            for (name, percent) in volumes {
                table.set(name, percent)?;
            }
            Ok(Some(table))
        })?,
    )?;
    Ok(())
}
