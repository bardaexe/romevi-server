// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Voice` (`romevi-script/src/api/voice.lua`): named ranges, each
//! player's range and transmitting, and channels, kept by the voice relay. While the server has
//! no voice (`set voice_radius` never set), every change answers nil and nothing is kept.
use crate::app::Hub;
use crate::world::voice::{Membership, Talk};
use romevi_script::mlua::{self, Lua, Table};
use std::sync::Weak;

mod effects;
mod talking;

/// Run `change` on what scripts set about voice; none while the server or its voice is gone.
fn with<R>(world: Option<&Weak<Hub>>, change: impl FnOnce(&mut Talk) -> R) -> Option<R> {
    world.and_then(Weak::upgrade)?.voice_talk(change)
}

/// A player id from a script's number; 0 (no player) when it is not one.
fn player(id: i64) -> u64 {
    u64::try_from(id).unwrap_or(0)
}

/// Player `id` left the server: their range, transmitting and channels go.
pub(in crate::resources) fn left(world: Option<&Weak<Hub>>, id: u64) {
    with(world, |talk| talk.forget(id));
}

/// `Voice`'s primitives (each answers nil while the server has no voice):
///
/// - `voiceRadius()`: the server's own radius, in metres;
/// - `voiceSetRange(name, metres)`, `voiceRemoveRange(name)`, `voiceRanges()`;
/// - `voiceSetPlayerRange(id, name?)`, `voicePlayerRange(id)`;
/// - `voiceTransmit(id, on)`, `voiceTransmitting(id)`;
/// - `voiceJoin(id, channel, how)`, `voiceLeave(id, channel)`, `voicePlayerChannels(id)`,
///   `voiceChannel(channel)` (the members' ids, in order);
/// - `voiceSetMuted(listener, speaker, muted)`, `voiceMuted(listener, speaker)`,
///   `voiceSetVolume(listener, speaker, percent)`, `voiceVolume(listener, speaker)`;
/// - `voiceTalking(id)`, `voiceTalkers()` (ids), `voiceHeardChannels(id)` (names, in order);
/// - `voiceSetChannelVolume(listener, channel, percent)`, `voiceChannelVolume(listener,
///   channel)`, `voiceChannelVolumes(listener)` (by channel);
/// - the effects' (`effects`).
pub(in crate::resources) fn primitives(lua: &Lua, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    ranges(lua, &table, world)?;
    players(lua, &table, world)?;
    channels(lua, &table, world)?;
    hearing(lua, &table, world)?;
    talking::primitives(lua, &table, world)?;
    effects::primitives(lua, &table, world)
}

/// What the server told the resources about voice, as `Voice`'s hooks: a player started or
/// stopped talking.
pub(in crate::resources) fn hooks(
    runtime: &mut romevi_script::Runtime,
    event: &romevi_session::resource::Event,
) {
    const HOOK: &str = "Voice.OnTalkingChanged";
    const ENDED: &str = "VoicePlayback.OnEnded";
    if event.name == crate::world::voice::TALKING && runtime.listens_to(HOOK) {
        runtime.fire(HOOK, &event.args);
    }
    if event.name == crate::world::voice::playback::PLAYBACK_ENDED && runtime.listens_to(ENDED) {
        runtime.fire(ENDED, &event.args);
    }
}

fn ranges(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceRadius",
        lua.create_function(move |_, ()| {
            Ok(hub
                .as_ref()
                .and_then(Weak::upgrade)
                .and_then(|hub| hub.voice_radius()))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceSetRange",
        lua.create_function(move |_, (name, metres): (String, f32)| {
            Ok(with(hub.as_ref(), |talk| talk.set_range(&name, metres)))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceRemoveRange",
        lua.create_function(move |_, name: String| {
            Ok(with(hub.as_ref(), |talk| talk.remove_range(&name)))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceRanges",
        lua.create_function(move |lua, ()| {
            let Some(ranges) = with(hub.as_ref(), |talk| talk.ranges().clone()) else {
                return Ok(None);
            };
            Some(lua.create_table_from(ranges)).transpose()
        })?,
    )?;
    Ok(())
}

fn players(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetPlayerRange",
        lua.create_function(move |_, (id, name): (i64, Option<String>)| {
            Ok(with(hub.as_ref(), |talk| {
                talk.set_player_range(player(id), name.as_deref())
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voicePlayerRange",
        lua.create_function(move |_, id: i64| {
            Ok(with(hub.as_ref(), |talk| {
                talk.player_range(player(id)).map(str::to_owned)
            })
            .flatten())
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceTransmit",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            Ok(with(hub.as_ref(), |talk| talk.set_transmitting(player(id), on)).is_some())
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceTransmitting",
        lua.create_function(move |_, id: i64| {
            Ok(with(hub.as_ref(), |talk| talk.transmitting(player(id))).unwrap_or(false))
        })?,
    )?;
    Ok(())
}

fn channels(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceJoin",
        lua.create_function(move |_, (id, channel, how): (i64, String, String)| {
            let Some(membership) = Membership::named(&how) else {
                return Ok(Some(false));
            };
            Ok(with(hub.as_ref(), |talk| {
                talk.join(player(id), &channel, membership)
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceLeave",
        lua.create_function(move |_, (id, channel): (i64, String)| {
            Ok(with(hub.as_ref(), |talk| talk.leave(player(id), &channel)).unwrap_or(false))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voicePlayerChannels",
        lua.create_function(move |lua, id: i64| {
            let channels = with(hub.as_ref(), |talk| {
                talk.player_channels(player(id))
                    .into_iter()
                    .map(|(name, how)| (name.to_owned(), how.name()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
            lua.create_table_from(channels)
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceChannel",
        lua.create_function(move |lua, channel: String| {
            let members = with(hub.as_ref(), |talk| {
                talk.channel(&channel)
                    .map(|members| members.keys().copied().collect::<Vec<_>>())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
            lua.create_sequence_from(members)
        })?,
    )?;
    Ok(())
}

/// How one listener hears one speaker: muted, or at a volume.
fn hearing(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetMuted",
        lua.create_function(move |_, (listener, speaker, muted): (i64, i64, bool)| {
            Ok(with(hub.as_ref(), |talk| {
                talk.set_muted(player(listener), player(speaker), muted)
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceMuted",
        lua.create_function(move |_, (listener, speaker): (i64, i64)| {
            Ok(with(hub.as_ref(), |talk| {
                talk.muted(player(listener), player(speaker))
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceSetVolume",
        lua.create_function(move |_, (listener, speaker, percent): (i64, i64, i64)| {
            let Ok(percent) = u8::try_from(percent) else {
                return Ok(Some(false));
            };
            Ok(with(hub.as_ref(), |talk| {
                talk.set_volume(player(listener), player(speaker), percent)
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceVolume",
        lua.create_function(move |_, (listener, speaker): (i64, i64)| {
            Ok(with(hub.as_ref(), |talk| {
                talk.volume(player(listener), player(speaker))
            }))
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
