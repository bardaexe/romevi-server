// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Assets` (`romevi-script/src/api/assets.lua`): what the running
//! resources stream (`P.assetFind`, `P.assetList`) and what a player's game last said about it
//! (`P.assetState`).

use crate::app::Hub;
use crate::resources::assets::Published;
use romevi_script::mlua::{self, Lua, Value};
use romevi_session::assets::Kind;
use romevi_session::assets::name::stem;
use romevi_session::assets::state::State;
use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

/// Add `Assets`' primitives to a server resource's primitives.
pub(in crate::resources) fn primitives(lua: &Lua, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let hub = world.cloned();
    table.set(
        "assetFind",
        lua.create_function(move |lua, name: String| find(lua, &hub, &name))?,
    )?;
    let hub = world.cloned();
    table.set(
        "assetList",
        lua.create_function(move |_, kind: Option<String>| list(&hub, kind.as_deref()))?,
    )?;
    let hub = world.cloned();
    table.set(
        "assetState",
        lua.create_function(move |_, player: i64| Ok(state(&hub, player)))?,
    )?;
    Ok(())
}

/// What the running resources stream now; none without a server (a check outside one).
fn published(hub: &Option<Weak<Hub>>) -> mlua::Result<Option<Arc<Published>>> {
    let Some(shared) = hub.as_ref().and_then(Weak::upgrade) else {
        return Ok(None);
    };
    let published = shared
        .streamed
        .read()
        .map_err(|_| mlua::Error::runtime("the assets are unavailable"))?
        .clone();
    Ok(Some(published))
}

/// `P.assetFind(name)`: the streamed asset of that game name, or nil.
fn find(lua: &Lua, hub: &Option<Weak<Hub>>, name: &str) -> mlua::Result<Value> {
    let Some(published) = published(hub)? else {
        return Ok(Value::Nil);
    };
    let Some((resource, file)) = published.find(name) else {
        return Ok(Value::Nil);
    };
    let info = lua.create_table()?;
    info.set("resource", resource)?;
    info.set("kind", file.kind.word())?;
    info.set("size", file.size)?;
    info.set("hash", file.hash.as_str())?;
    info.set("replace", file.replace)?;
    Ok(Value::Table(info))
}

/// `P.assetList(kind?)`: the game names of the streamed assets, sorted, each once.
fn list(hub: &Option<Weak<Hub>>, kind: Option<&str>) -> mlua::Result<Vec<String>> {
    let kind = kind.and_then(Kind::from_word);
    let Some(published) = published(hub)? else {
        return Ok(Vec::new());
    };
    let names: BTreeSet<String> = published
        .index
        .files()
        .filter(|(_, file)| kind.is_none_or(|kind| file.kind == kind))
        .map(|(_, file)| file.game_name.clone().unwrap_or_else(|| stem(file.leaf())))
        .collect();
    Ok(names.into_iter().collect())
}

/// `P.assetState(player)`: what the player's game last said, as a word, bytes and total;
/// "ready" when nothing is streamed.
fn state(hub: &Option<Weak<Hub>>, player: i64) -> (&'static str, u64, u64) {
    let Some(shared) = hub.as_ref().and_then(Weak::upgrade) else {
        return ("ready", 0, 0);
    };
    let nothing_streamed = shared
        .streamed
        .read()
        .is_ok_and(|published| published.version().is_none());
    if nothing_streamed {
        return ("ready", 0, 0);
    }
    let report = shared
        .asset_states
        .lock()
        .map(|states| states.of(u64::try_from(player).unwrap_or(0)))
        .unwrap_or_default();
    let word = match report.state {
        State::Unknown => "unknown",
        other => other.word(),
    };
    (word, report.bytes, report.total)
}
