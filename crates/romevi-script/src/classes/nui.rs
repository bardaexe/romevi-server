// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's page (`ui_page`) runs in each player's game; the resource's script talks to it
//! with the `Nui` group (`api/nui.lua`), built on [`primitives`] and [`Runtime::nui_hook`].
use crate::runtime::{Outbound, Resource, Runtime, State};
use mlua::{MultiValue, Table, Value};
use romevi_session::packet::{MAX_PACKET, ToClient, surely_within};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Data this small fits a packet with whatever goes around it.
const SMALL: usize = MAX_PACKET / 2;
/// The longest name of a page's callback.
const MAX_CALLBACK_NAME: usize = 64;

/// A callback's name as it appears in the page's URL.
pub(crate) fn callback_name(name: &str) -> mlua::Result<()> {
    if name.is_empty()
        || name.len() > MAX_CALLBACK_NAME
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'/'))
    {
        return Err(mlua::Error::runtime(format!(
            "`{name}` cannot be a NUI callback's name: 1 to 64 letters, digits, `_`, `-`, `.`, `:` or `/`"
        )));
    }
    Ok(())
}

/// Whether player `id` is in the server's world now (the list the server last gave the runtime).
pub(crate) fn here(state: &State, id: i64) -> bool {
    state
        .players
        .iter()
        .any(|player| i64::try_from(player.id) == Ok(id))
}

/// The primitives of `Nui` (`api/nui.lua`):
///
/// - `nuiSend(target, data)`: hands the data (plain values and tables) as JSON to the resource's page of player `target`
///   (-1: everyone here). False when the player is not here; an error text when it is too large.
/// - `nuiFocus(target, focus, cursor)`: the page gets the keyboard, and the mouse. False when the
///   player is not here.
///
/// A page's call reaches `Nui.OnCallback` through [`Runtime::nui_hook`].
pub(crate) fn primitives(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    nui_send(resource, primitives)?;
    nui_tripwire(resource, primitives)?;
    nui_focus(resource, primitives)?;
    nui_limit(resource, primitives)?;
    nui_size(resource, primitives)
}

/// `nuiSize(name, bytes)`: a page's call of `name` carries at most `bytes` of JSON; nil lifts it.
fn nui_size(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "nuiSize",
        lua.create_function(move |_, (name, bytes): (String, Option<usize>)| {
            callback_name(&name)?;
            super::lock(&state)?
                .rates
                .set_size(&crate::runtime::rate::callback(&name), bytes);
            Ok(())
        })?,
    )
}

/// `nuiLimit(name, count, milliseconds)`: each player's page calls callback `name` at most
/// `count` times in any `milliseconds`; `count` nil lifts the limit.
fn nui_limit(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "nuiLimit",
        lua.create_function(
            move |_, (name, count, milliseconds): (String, Option<u64>, Option<u64>)| {
                callback_name(&name)?;
                let limit = crate::runtime::rate::Limit::of(count, milliseconds)?;
                super::lock(&state)?
                    .rates
                    .set(&crate::runtime::rate::callback(&name), limit);
                Ok(())
            },
        )?,
    )
}

/// `nuiTripwire(name)`: the resource's page never calls callback `name`.
fn nui_tripwire(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "nuiTripwire",
        lua.create_function(move |_, name: String| {
            callback_name(&name)?;
            super::lock(&state)?.tripwires.insert(name);
            Ok(())
        })?,
    )
}

/// `nuiSend`.
fn nui_send(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let owner: String = primitives.get("name")?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "nuiSend",
        lua.create_function(move |lua, (target, data): (i64, Value)| {
            let data: serde_json::Value = match crate::from_lua(lua, data) {
                Ok(data) => data,
                Err(error) => return Ok((false, Some(crate::failure::message(&error)))),
            };
            let small = surely_within(&data, SMALL);
            let packet = ToClient::NuiMessage {
                resource: owner.clone(),
                data,
            };
            // The host encodes it to send it; here only one that may be too large is tried.
            if !small && packet.encode().is_err() {
                return Ok((
                    false,
                    Some(format!(
                        "the data is too large: at most {} KiB as JSON",
                        MAX_PACKET / crate::KIB
                    )),
                ));
            }
            let ToClient::NuiMessage { resource, data } = packet else {
                unreachable!()
            };
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if target != -1 && !here(&state, target) {
                return Ok((false, None));
            }
            if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
                return Ok((
                    false,
                    Some("too much waits to go out; send less at once".to_owned()),
                ));
            }
            state.outgoing.push_back(Outbound::NuiMessage {
                target,
                resource,
                data,
            });
            Ok((true, None))
        })?,
    )?;
    Ok(())
}

/// `nuiFocus`.
fn nui_focus(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let owner: String = primitives.get("name")?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "nuiFocus",
        lua.create_function(move |_, (target, focus, cursor): (i64, bool, bool)| {
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if !here(&state, target) {
                return Ok((false, None));
            }
            if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
                return Ok((
                    false,
                    Some("too much waits to go out; send less at once".to_owned()),
                ));
            }
            state.outgoing.push_back(Outbound::NuiFocus {
                target,
                resource: owner.clone(),
                focus,
                cursor,
            });
            Ok((true, None))
        })?,
    )
}

impl Runtime {
    /// Whether `resource` answers its page's callback `name`.
    pub fn answers_callback(&self, resource: &str, name: &str) -> bool {
        let hook = format!("Nui.OnCallback {name}");
        self.resources.get(resource).is_some_and(|running| {
            let state = running.state.lock();
            state.is_ok_and(|state| state.listening.contains_key(&hook))
        })
    }

    /// Whether `resource` says its page never calls `name`.
    pub fn is_tripwire(&self, resource: &str, name: &str) -> bool {
        self.resources.get(resource).is_some_and(|running| {
            let state = running.state.lock();
            state.is_ok_and(|state| state.tripwires.contains(name))
        })
    }

    /// A player's page called `name` and resource `resource` hears it with `Nui.OnCallback`:
    /// its handlers run as threads, and the first to finish answers the page (200 with what it
    /// returned, 500 when it failed). False when the resource has no such handler, so that the
    /// old `RegisterNUICallback` may answer.
    pub(crate) fn nui_hook(
        &mut self,
        resource: &str,
        name: &str,
        (player, id): (u64, u64),
        body: &serde_json::Value,
    ) -> bool {
        let hook = format!("Nui.OnCallback {name}");
        let Some(running) = self.resources.get(resource) else {
            return false;
        };
        if !running
            .state
            .lock()
            .is_ok_and(|state| state.listening.contains_key(&hook))
        {
            return false;
        }
        let state = Arc::clone(&running.state);
        let answered = Arc::new(AtomicBool::new(false));
        self.fire_with(&hook, |target, lua| {
            // Only the resource whose page called: the others' `from` skips them.
            if target != resource {
                return Ok(MultiValue::new());
            }
            let (state, once) = (Arc::clone(&state), Arc::clone(&answered));
            let owner = resource.to_owned();
            let reply = lua.create_function(move |lua, (ok, data): (bool, Value)| {
                let body: serde_json::Value = match crate::from_lua(lua, data) {
                    Ok(body) => body,
                    Err(error) => return Ok(Some(crate::failure::message(&error))),
                };
                if once.swap(true, Ordering::AcqRel) {
                    return Ok(None);
                }
                let (status, body) = if ok {
                    (crate::runtime::STATUS_OK, body)
                } else {
                    (
                        crate::runtime::STATUS_FAILED,
                        serde_json::json!({"error": "the callback failed"}),
                    )
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() < crate::runtime::RESOURCE_QUEUE {
                    state.outgoing.push_back(Outbound::NuiReply {
                        resource: owner.clone(),
                        player,
                        id,
                        status,
                        body,
                    });
                }
                Ok(None)
            })?;
            Ok(MultiValue::from_vec(vec![
                Value::String(lua.create_string(resource)?),
                Value::Integer(i64::try_from(player).map_err(mlua::Error::external)?),
                crate::to_lua(lua, body)?,
                Value::Function(reply),
            ]))
        });
        true
    }

    /// Player `player` took the keyboard and mouse back from resource `resource`'s page (they
    /// held Escape): that resource hears it with `Nui.OnFocusLost`.
    pub fn nui_released(&mut self, resource: &str, player: u64) {
        self.fire(
            "Nui.OnFocusLost",
            &[serde_json::json!(resource), serde_json::json!(player)],
        );
    }
}
