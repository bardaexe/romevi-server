// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Arrival` (`romevi-script/src/api/arrival.lua`), a player while they
//! connect: its primitives, and the hooks `Player.OnConnecting` (asked when a join reaches the
//! resources) and `Player.OnConnectingEnded`. The arrivals themselves are the hub's
//! (`app::arrivals`).
use std::sync::Weak;

use romevi_script::{Runtime, mlua};
use romevi_session::Held;
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::arrivals::Ending;
use crate::identity::arrivals::Newcomer;

/// The hook asked when a join reaches the resources.
const CONNECTING: &str = "Player.OnConnecting";
/// The hook told how a wait the resources decided on ended.
const ENDED: &str = "Player.OnConnectingEnded";

/// An arrival as a hook and `Player.GetArrivals()` hand it to the scripts.
fn state(arrival: u64, who: &Newcomer) -> Value {
    json!({
        "id": arrival,
        "name": who.name,
        "account": who.account.as_ref().map(|account| format!("account:{account}")),
        "identifiers": who.identifiers(),
    })
}

/// Arrival `id`'s join reached the resources: `Player.OnConnecting`, then what its answers
/// settle (a refusal ends the wait; nobody holding lets them in).
pub(in crate::resources) fn connecting(runtime: &mut Runtime, shared: &Hub, id: u64) {
    let Some(who) = shared.arrival(id) else {
        return;
    };
    shared.arrival_asking(Some(id));
    let allowed = !runtime.listens_to(CONNECTING) || runtime.fire(CONNECTING, &[state(id, &who)]);
    shared.arrival_asking(None);
    shared.arrival_asked(id, allowed);
}

/// The waits that ended without a seat since the last call, told as
/// `Player.OnConnectingEnded`.
pub(in crate::resources) fn endings(runtime: &mut Runtime, shared: &Hub) {
    for ending in shared.take_arrival_endings() {
        ended(runtime, &ending);
    }
}

/// `player` joins (the resources know them now, and `Player.OnJoining` comes next): the wait
/// that gave them their seat, if a resource decided on it, ends as `'joined'`.
pub(in crate::resources) fn joined(runtime: &mut Runtime, shared: &Hub, player: u64) {
    if let Some(ending) = shared.take_joined_ending(romevi_session::PlayerId::new(player)) {
        ended(runtime, &ending);
    }
}

/// `Player.OnConnectingEnded` for one ending.
fn ended(runtime: &mut Runtime, ending: &Ending) {
    if runtime.listens_to(ENDED) {
        let arrival = state(ending.arrival, &ending.who);
        runtime.fire(ENDED, &[arrival, json!(ending.outcome.word())]);
    }
}

/// A script's message and progress as what the arrival is shown.
fn held(message: Option<String>, progress: Option<f64>) -> Held {
    Held {
        message: message.unwrap_or_default(),
        progress: progress.map(|progress| progress.clamp(0.0, 1.0) as f32),
    }
}

/// `(true, nil)`, or `(false, why)`.
fn answered(result: Result<(), &'static str>) -> (bool, Option<&'static str>) {
    match result {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why)),
    }
}

/// Add `Arrival`'s primitives (and `Player.GetArrivals`') to resource `owner`'s `P`.
pub(super) fn primitives(
    owner: &str,
    lua: &mlua::Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let primitives = romevi_script::primitives(lua)?;
    let id = |value: i64| u64::try_from(value).unwrap_or(0);
    let (hub, name) = (world.clone(), owner.to_owned());
    primitives.set(
        "arrivalHold",
        lua.create_function(
            move |_, (arrival, message, progress): (i64, Option<String>, Option<f64>)| {
                let Some(shared) = hub.upgrade() else {
                    return Ok((false, Some("gone")));
                };
                let asked = (id(arrival), name.as_str());
                Ok(answered(
                    shared.arrival_hold(asked, held(message, progress)),
                ))
            },
        )?,
    )?;
    let (hub, name) = (world.clone(), owner.to_owned());
    primitives.set(
        "arrivalShow",
        lua.create_function(
            move |_, (arrival, message, progress): (i64, String, Option<f64>)| {
                let Some(shared) = hub.upgrade() else {
                    return Ok((false, Some("gone")));
                };
                let asked = (id(arrival), name.as_str());
                Ok(answered(
                    shared.arrival_show(asked, held(Some(message), progress)),
                ))
            },
        )?,
    )?;
    let (hub, name) = (world.clone(), owner.to_owned());
    primitives.set(
        "arrivalAllow",
        lua.create_function(move |_, arrival: i64| {
            let Some(shared) = hub.upgrade() else {
                return Ok((false, Some("gone")));
            };
            Ok(answered(shared.arrival_allow((id(arrival), name.as_str()))))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "arrivalRefuse",
        lua.create_function(move |_, (arrival, message): (i64, String)| {
            Ok(hub
                .upgrade()
                .is_some_and(|shared| shared.arrival_refuse(id(arrival), &message)))
        })?,
    )?;
    readers(lua, &primitives, world)
}

/// What scripts read of the arrivals.
fn readers(lua: &mlua::Lua, primitives: &mlua::Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let id = |value: i64| u64::try_from(value).unwrap_or(0);
    let hub = world.clone();
    primitives.set(
        "arrivalWaiting",
        lua.create_function(move |_, arrival: i64| {
            Ok(hub
                .upgrade()
                .is_some_and(|shared| shared.arrival_waiting(id(arrival))))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "arrivalPlayer",
        lua.create_function(move |_, arrival: i64| {
            Ok(hub
                .upgrade()
                .and_then(|shared| shared.arrival_player(id(arrival)))
                .map(|player| player.get()))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "arrivals",
        lua.create_function(move |lua, ()| {
            let listed = hub
                .upgrade()
                .map(|shared| shared.arrivals_listed())
                .unwrap_or_default();
            let list = lua.create_table()?;
            for (index, listed) in listed.iter().enumerate() {
                let who = &listed.who;
                let entry = lua.create_table()?;
                entry.set("id", listed.arrival)?;
                entry.set("name", who.name.as_str())?;
                entry.set(
                    "account",
                    who.account
                        .as_ref()
                        .map(|account| format!("account:{account}")),
                )?;
                entry.set("identifiers", who.identifiers())?;
                list.set(index + 1, entry)?;
            }
            Ok(list)
        })?,
    )?;
    Ok(())
}
