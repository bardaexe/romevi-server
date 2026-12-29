// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource's Lua state in the game gets: the in-game API's primitives and the page's.

use super::*;
use crate::runtime::Resource;
use mlua::{Function, MultiValue, Value};
use romevi_session::packet::{self, Page, ToServer};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

impl Runner {
    /// The game's primitives of the in-game API (`ingame/api.lua` says what each does).
    pub(super) fn install_api(
        &self,
        primitives: &mlua::Table,
        shared: &Arc<Mutex<Shared>>,
        resource: &Resource,
        name: &str,
    ) -> mlua::Result<()> {
        self.natives_and_keys(primitives, resource, name)?;
        self.voice(primitives, resource, name)?;
        self.screen_text(primitives, resource, name)?;
        self.map_props(primitives, resource, name)?;
        self.drivetrain(primitives, resource, name)?;
        self.shared_clock(primitives, resource)?;
        self.reports_and_messages(primitives, shared, resource)
    }

    /// The server's clock for the frames from now on, as the game reckons it (none before its
    /// first view): what `Timer.ServerNow` gives.
    pub fn server_clock(&mut self, at: Option<u32>) {
        if let Ok(mut clock) = self.server_clock.lock() {
            *clock = at;
        }
    }

    /// `serverNow()`: the server's clock as the frame gave it, or nil.
    fn shared_clock(&self, primitives: &mlua::Table, resource: &Resource) -> mlua::Result<()> {
        let clock = Arc::clone(&self.server_clock);
        primitives.set(
            "serverNow",
            resource
                .vm
                .lua
                .create_function(move |_, ()| Ok(*locked(&clock)?))?,
        )
    }

    /// `voiceLocal(call, player, value?)`: one of the game's voice calls about `player` (the
    /// in-game `Voice`): its answer, or nil and why not.
    fn voice(&self, primitives: &mlua::Table, resource: &Resource, name: &str) -> mlua::Result<()> {
        let lua = &resource.vm.lua;
        let (game, owner) = (self.game.clone(), name.to_owned());
        primitives.set(
            "voiceLocal",
            lua.create_function(move |lua, (call, player, value): (u64, i64, Value)| {
                let Some(game) = &game else {
                    return Ok((Value::Nil, Some("voice does not run here".to_owned())));
                };
                let mut args = vec![serde_json::json!(player)];
                if !value.is_nil() {
                    args.push(crate::from_lua(lua, value)?);
                }
                match game.voice(&owner, call, args) {
                    Ok(results) => {
                        let answer = match results.first() {
                            Some(first) => crate::to_lua(lua, first)?,
                            None => Value::Nil,
                        };
                        Ok((answer, None))
                    }
                    Err(why) => Ok((Value::Nil, Some(why))),
                }
            })?,
        )
    }

    /// `screenText(call, ...)`: one of the game's calls of its text on the screen (the in-game
    /// `ScreenText`), with the arguments as JSON: its answer, or nil and why not.
    fn screen_text(
        &self,
        primitives: &mlua::Table,
        resource: &Resource,
        name: &str,
    ) -> mlua::Result<()> {
        let lua = &resource.vm.lua;
        let (game, owner) = (self.game.clone(), name.to_owned());
        primitives.set(
            "screenText",
            lua.create_function(move |lua, (call, args): (u64, MultiValue)| {
                let Some(game) = &game else {
                    return Ok((Value::Nil, Some("text is not drawn here".to_owned())));
                };
                let args = args
                    .into_iter()
                    .map(|value| crate::from_lua(lua, value))
                    .collect::<mlua::Result<Vec<serde_json::Value>>>()?;
                match game.screen_text(&owner, call, args) {
                    Ok(results) => {
                        let answer = match results.first() {
                            Some(first) => crate::to_lua(lua, first)?,
                            None => Value::Nil,
                        };
                        Ok((answer, None))
                    }
                    Err(why) => Ok((Value::Nil, Some(why))),
                }
            })?,
        )
    }

    /// `nativeInvoke`, `keyCode` and `keyState`.
    fn natives_and_keys(
        &self,
        primitives: &mlua::Table,
        resource: &Resource,
        name: &str,
    ) -> mlua::Result<()> {
        let lua = &resource.vm.lua;
        let (game, owner) = (self.game.clone(), name.to_owned());
        primitives.set(
            "nativeInvoke",
            lua.create_function(move |lua, (hash, args): (i64, MultiValue)| {
                let fail = |why: String| -> mlua::Result<MultiValue> {
                    Ok(MultiValue::from_iter([
                        Value::Boolean(false),
                        Value::String(lua.create_string(why)?),
                    ]))
                };
                let (native, wire) = match crate::natives::wire(lua, hash, args) {
                    Ok(found) => found,
                    Err(why) => return fail(why),
                };
                let Some(game) = &game else {
                    return fail(format!("{}: natives do not run here", native.name));
                };
                match game.invoke(&owner, native.hash, wire) {
                    Ok(results) => {
                        let mut values = MultiValue::from_iter([Value::Boolean(true)]);
                        for value in &results {
                            values.push_back(crate::natives::result(lua, value)?);
                        }
                        Ok(values)
                    }
                    // The game's own reasons name the native already.
                    Err(error) if error.starts_with(&format!("{}:", native.name)) => fail(error),
                    Err(error) => fail(format!("{}: {error}", native.name)),
                }
            })?,
        )?;
        primitives.set(
            "keyCode",
            lua.create_function(|_, key: Value| {
                Ok(match keys::from_lua(&key) {
                    Ok(code) => (Some(code), None),
                    Err(error) => (None, Some(crate::failure::message(&error))),
                })
            })?,
        )?;
        let state = Arc::clone(&self.keys);
        primitives.set(
            "keyState",
            lua.create_function(move |_, (which, code): (u8, u32)| {
                Ok(locked(&state)?.state(which, code))
            })?,
        )?;
        Ok(())
    }

    /// `report`, `currentTask` and `onMessage`.
    fn reports_and_messages(
        &self,
        primitives: &mlua::Table,
        shared: &Arc<Mutex<Shared>>,
        resource: &Resource,
    ) -> mlua::Result<()> {
        let lua = &resource.vm.lua;
        let (out, reports, clock) = (
            Arc::clone(shared),
            Arc::clone(&self.reports),
            Arc::clone(&resource.state),
        );
        primitives.set(
            "report",
            lua.create_function(move |lua, data: Value| {
                let data: serde_json::Value = crate::from_lua(lua, data)?;
                let size = serde_json::to_vec(&data).map_or(usize::MAX, |bytes| bytes.len());
                if size > packet::MAX_REPORT {
                    return Err(mlua::Error::runtime(format!(
                        "Server.Report: at most {} KiB of data",
                        packet::MAX_REPORT / crate::KIB
                    )));
                }
                let mut shared = locked(&out)?;
                let task = shared.current.ok_or_else(|| {
                    mlua::Error::runtime(
                        "Server.Report works inside an in-game function's run (or a page \
                         callback it registered, while it runs)",
                    )
                })?;
                let now = locked(&clock)?.now;
                let mut recent = locked(&reports)?;
                while recent
                    .front()
                    .is_some_and(|at| now.saturating_sub(*at) >= Duration::from_secs(1))
                {
                    recent.pop_front();
                }
                // Over the rate the report is dropped; the function is told, and goes on.
                if recent.len() >= packet::MAX_REPORTS_PER_SECOND {
                    return Ok(false);
                }
                recent.push_back(now);
                shared.packets.push(ToServer::Report { task, data });
                Ok(true)
            })?,
        )?;
        let current = Arc::clone(shared);
        primitives.set(
            "currentTask",
            lua.create_function(move |_, ()| Ok(locked(&current)?.current))?,
        )?;
        let on = Arc::clone(shared);
        primitives.set(
            "onMessage",
            lua.create_function(move |_, (task, handler): (u64, Function)| {
                locked(&on)?.handlers.insert(task, handler);
                Ok(())
            })?,
        )
    }
}

/// The resource's own page, here in the game: the primitives of `Nui.Send`, `Nui.SetFocus` and
/// `Nui.OnCallback`.
pub(super) fn install_page(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, owner) = (Arc::clone(shared), name.to_owned());
    let page = move |page: Page| -> mlua::Result<()> {
        let mut shared = locked(&out)?;
        if shared.pages.len() >= MAX_PAGES {
            return Err(mlua::Error::runtime(
                "too much said to the page at once: spread it over Thread.Wait(0)",
            ));
        }
        shared.pages.push(page);
        Ok(())
    };
    let message = page.clone();
    let resource = owner.clone();
    primitives.set(
        "nuiSend",
        lua.create_function(move |lua, data: Value| {
            message(Page::Message {
                resource: resource.clone(),
                data: crate::from_lua(lua, data)?,
            })
        })?,
    )?;
    let focus = page.clone();
    let resource = owner.clone();
    primitives.set(
        "nuiFocus",
        lua.create_function(move |_, (has_focus, has_cursor): (bool, Option<bool>)| {
            focus(Page::Focus {
                resource: resource.clone(),
                focus: has_focus,
                cursor: has_cursor.unwrap_or(false),
            })
        })?,
    )?;
    install_callbacks(lua, primitives, shared, owner)
}

/// The primitives of `Nui.OnCallback`: a name taken and given back, and the run a handler acts for.
fn install_callbacks(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    owner: String,
) -> mlua::Result<()> {
    let (registry, resource) = (Arc::clone(shared), owner.clone());
    primitives.set(
        "nuiCallback",
        lua.create_function(move |_, (name, handler): (String, Function)| {
            crate::nui::callback_name(&name)?;
            let mut shared = locked(&registry)?;
            if !shared.callbacks.contains_key(&name) && shared.callbacks.len() >= MAX_CALLBACKS {
                return Err(mlua::Error::runtime(format!(
                    "a resource takes at most {MAX_CALLBACKS} page callbacks in the game"
                )));
            }
            if shared.callbacks.insert(name.clone(), handler).is_none() {
                shared.pages.push(Page::Callback {
                    resource: resource.clone(),
                    name,
                });
            }
            Ok(())
        })?,
    )?;
    let registry = Arc::clone(shared);
    primitives.set(
        "nuiCallbackEnd",
        lua.create_function(move |_, name: String| {
            let mut shared = locked(&registry)?;
            if shared.callbacks.remove(&name).is_some() {
                // Past the frame's bound too: a name left behind would never reach the server.
                shared.pages.push(Page::CallbackEnd {
                    resource: owner.clone(),
                    name,
                });
            }
            Ok(())
        })?,
    )?;
    let acting = Arc::clone(shared);
    primitives.set(
        "actAs",
        lua.create_function(move |_, task: u64| {
            locked(&acting)?.current = Some(task);
            Ok(())
        })?,
    )
}
