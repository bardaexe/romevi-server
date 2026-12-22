// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Voice`'s primitives on effects: how a voice sounds, and to whom (`world/voice/effects.rs`
//! keeps and decides it). Each change answers nil while the server has no voice, and false for
//! an effect that does not exist:
//!
//! - `voiceSetEffect(name, numbers)` and `voiceSetChannelEffect(channel, name?)`, which also
//!   answer whether there was no room for one more; `voiceRemoveEffect(name)`;
//! - `voiceEffects()` (the numbers by name, `fade` in hundredths), `voiceChannelEffect(channel)`;
//! - `voiceSetPlayerEffect(id, name?)`, `voicePlayerEffect(id)`;
//! - `voiceSetListenerEffect(id, name?, scope)`, `voiceListenerEffect(id)` (name and scope);
//! - `voiceSetPairEffect(listener, speaker, name or false or nil)`, `voicePairEffect(listener,
//!   speaker)`;
//! - `voiceHeardEffect(listener, speaker, channel?)`.
use super::{player, with};
use crate::app::Hub;
use crate::world::voice::effects::{Effects, Pair, Refused, Scope};
use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::voice_effect::{NO_EFFECT, VoiceEffect};
use std::sync::Weak;

/// A change's answer to `voice.lua`: whether it was made (nil: no voice), and whether it was
/// refused for want of room.
type Answer = (Option<bool>, bool);

fn answer(done: Option<Result<(), Refused>>) -> Answer {
    (
        done.map(|done| done.is_ok()),
        done == Some(Err(Refused::Full)),
    )
}

/// Runs `change` on the assignments of effects; none while the server has no voice.
fn assign<R>(world: Option<&Weak<Hub>>, change: impl FnOnce(&mut Effects) -> R) -> Option<R> {
    with(world, |talk| change(&mut talk.effects))
}

pub(super) fn primitives(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    definitions(lua, table, world)?;
    channels(lua, table, world)?;
    players(lua, table, world)?;
    pairs(lua, table, world)
}

/// The definition a script's checked numbers make; the table it goes into gives it its id.
fn definition(numbers: &Table) -> mlua::Result<VoiceEffect> {
    Ok(VoiceEffect {
        id: NO_EFFECT,
        highpass: numbers.get("highpass")?,
        lowpass: numbers.get("lowpass")?,
        drive: numbers.get("drive")?,
        noise: numbers.get("noise")?,
        squelch: numbers.get("squelch")?,
        reverb: numbers.get("reverb")?,
        room: numbers.get("room")?,
        fade: numbers.get("fade")?,
        volume: numbers.get("volume")?,
    })
}

/// A definition's numbers as `voice.lua` reads them; its id stays the server's.
fn numbers(lua: &Lua, effect: &VoiceEffect) -> mlua::Result<Table> {
    lua.create_table_from([
        ("highpass", effect.highpass),
        ("lowpass", effect.lowpass),
        ("drive", effect.drive.into()),
        ("noise", effect.noise.into()),
        ("squelch", effect.squelch.into()),
        ("reverb", effect.reverb.into()),
        ("room", effect.room.into()),
        ("fade", effect.fade),
        ("volume", effect.volume.into()),
    ])
}

fn definitions(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetEffect",
        lua.create_function(move |_, (name, numbers): (String, Table)| {
            let effect = definition(&numbers)?;
            let done = hub.as_ref().and_then(Weak::upgrade).and_then(|hub| {
                hub.change_voice_effects(|effects| effects.define(&name, effect).map(|()| true))
            });
            Ok(answer(done.map(|done| done.map(drop))))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceRemoveEffect",
        lua.create_function(move |_, name: String| {
            let removed = hub.as_ref().and_then(Weak::upgrade).and_then(|hub| {
                hub.change_voice_effects(|effects| Ok::<_, Refused>(effects.remove(&name)))
            });
            Ok(removed == Some(Ok(true)))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceEffects",
        lua.create_function(move |lua, ()| {
            let defined = assign(hub.as_ref(), |effects| effects.defined().clone());
            let by_name = lua.create_table()?;
            for (name, effect) in defined.unwrap_or_default() {
                by_name.set(name, numbers(lua, &effect)?)?;
            }
            Ok(by_name)
        })?,
    )?;
    Ok(())
}

fn channels(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetChannelEffect",
        lua.create_function(move |_, (channel, name): (String, Option<String>)| {
            Ok(answer(assign(hub.as_ref(), |effects| {
                effects.set_channel(&channel, name.as_deref())
            })))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceChannelEffect",
        lua.create_function(move |_, channel: String| {
            Ok(assign(hub.as_ref(), |effects| {
                effects.channel(&channel).map(str::to_owned)
            })
            .flatten())
        })?,
    )?;
    Ok(())
}

/// A player's effect as a speaker, and as a listener.
fn players(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetPlayerEffect",
        lua.create_function(move |_, (id, name): (i64, Option<String>)| {
            Ok(answer(assign(hub.as_ref(), |effects| {
                effects.set_speaker(player(id), name.as_deref())
            })))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voicePlayerEffect",
        lua.create_function(move |_, id: i64| {
            Ok(assign(hub.as_ref(), |effects| {
                effects.speaker(player(id)).map(str::to_owned)
            })
            .flatten())
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceSetListenerEffect",
        lua.create_function(move |_, (id, name, scope): (i64, Option<String>, String)| {
            let Some(scope) = Scope::named(&scope) else {
                return Ok((Some(false), false));
            };
            Ok(answer(assign(hub.as_ref(), |effects| {
                effects.set_listener(player(id), name.as_deref().map(|name| (name, scope)))
            })))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceListenerEffect",
        lua.create_function(move |_, id: i64| {
            let set = assign(hub.as_ref(), |effects| {
                let (name, scope) = effects.listener(player(id))?;
                Some((name.to_owned(), scope.name()))
            });
            Ok(set.flatten().unzip())
        })?,
    )?;
    Ok(())
}

/// What a script gives for a pair: nil for nothing, false for plain, or an effect's name.
fn pair(effect: Value) -> mlua::Result<Option<Pair>> {
    match effect {
        Value::Nil => Ok(None),
        Value::Boolean(false) => Ok(Some(Pair::Plain)),
        Value::String(name) => Ok(Some(Pair::Named(name.to_str()?.to_owned()))),
        _ => Err(mlua::Error::runtime(
            "a pair's effect is a name, false or nil",
        )),
    }
}

fn pairs(lua: &Lua, table: &Table, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let hub = world.cloned();
    table.set(
        "voiceSetPairEffect",
        lua.create_function(move |_, (listener, speaker, effect): (i64, i64, Value)| {
            let pair = pair(effect)?;
            Ok(answer(assign(hub.as_ref(), |effects| {
                effects.set_pair(player(listener), player(speaker), pair)
            })))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voicePairEffect",
        lua.create_function(move |lua, (listener, speaker): (i64, i64)| {
            let set = assign(hub.as_ref(), |effects| {
                effects.pair(player(listener), player(speaker)).cloned()
            });
            match set.flatten() {
                None => Ok(Value::Nil),
                Some(Pair::Plain) => Ok(Value::Boolean(false)),
                Some(Pair::Named(name)) => Ok(Value::String(lua.create_string(name)?)),
            }
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "voiceHeardEffect",
        lua.create_function(
            move |_, (listener, speaker, channel): (i64, i64, Option<String>)| {
                Ok(assign(hub.as_ref(), |effects| {
                    match &channel {
                        Some(channel) => effects.named_on(player(listener), channel),
                        None => effects.named_near(player(listener), player(speaker)),
                    }
                    .map(str::to_owned)
                })
                .flatten())
            },
        )?,
    )?;
    Ok(())
}
