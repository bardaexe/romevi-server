//! NUI from the server: a resource's page (`ui_page`) runs in each player's game; the
//! resource's server script talks to it, in FiveM's words with the player first.
//!
//! - `SendNUIMessage(player, data)`: the page gets `data` as a `message` event (-1: everyone).
//! - `SetNuiFocus(player, hasFocus, hasCursor)`: the page gets the keyboard, and the mouse.
//! - `RegisterNUICallback(name, function(data, cb) ... end)`: what the page calls with
//!   `fetch('https://<resource>/<name>')`; `source` is the player, `cb(value)` answers.
//!
//! In a player's game (legacy client scripts, [`install_local`]) they are FiveM's own, without
//! the player: the page is this game's.
use crate::runtime::{Outbound, Resource};
use mlua::{Function, LuaSerdeExt, Value};
use romevi_session::packet::{MAX_PACKET, ToClient};
use std::sync::Arc;

/// The most callbacks one resource registers.
const CALLBACKS: usize = 256;

fn target(player: i64) -> mlua::Result<i64> {
    if player == -1 || player > 0 {
        Ok(player)
    } else {
        Err(mlua::Error::runtime(
            "a player is required first: SendNUIMessage(player, data), -1 for everyone",
        ))
    }
}

/// A callback's name as it appears in the page's URL.
pub(crate) fn callback_name(name: &str) -> mlua::Result<()> {
    if name.is_empty()
        || name.len() > 64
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

pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let globals = lua.globals();
    let owner = name.to_owned();
    let state = Arc::clone(&resource.state);
    globals.set(
        "SendNUIMessage",
        lua.create_function(move |lua, (player, data): (i64, Value)| {
            let target = target(player)?;
            let data: serde_json::Value = lua.from_value(data)?;
            // Refused here, where the script can see it, rather than dropped later.
            let packet = ToClient::NuiMessage {
                resource: owner.clone(),
                data,
            };
            if packet.encode().is_err() {
                return Err(mlua::Error::runtime(format!(
                    "the message is too large: at most {} KiB as JSON",
                    MAX_PACKET / 1024
                )));
            }
            let ToClient::NuiMessage { resource, data } = packet else {
                unreachable!()
            };
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 {
                return Err(mlua::Error::runtime("outgoing limit"));
            }
            state.outgoing.push_back(Outbound::NuiMessage {
                target,
                resource,
                data,
            });
            Ok(())
        })?,
    )?;
    let owner = name.to_owned();
    let state = Arc::clone(&resource.state);
    globals.set(
        "SetNuiFocus",
        lua.create_function(
            move |_, (player, focus, cursor): (i64, bool, Option<bool>)| {
                let target = target(player)?;
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() >= 256 {
                    return Err(mlua::Error::runtime("outgoing limit"));
                }
                state.outgoing.push_back(Outbound::NuiFocus {
                    target,
                    resource: owner.clone(),
                    focus,
                    cursor: cursor.unwrap_or(false),
                });
                Ok(())
            },
        )?,
    )?;
    let state = Arc::clone(&resource.state);
    let register = lua.create_function(move |_, (name, handler): (String, Function)| {
        callback_name(&name)?;
        let mut state = state
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        if state.nui.len() >= CALLBACKS && !state.nui.contains_key(&name) {
            return Err(mlua::Error::runtime("NUI callback limit"));
        }
        state.nui.insert(name, handler);
        Ok(())
    })?;
    globals.set("RegisterNUICallback", register.clone())?;
    globals.set("RegisterNuiCallback", register)
}

/// The page functions of a legacy client script: the resource's page in this game.
pub(crate) fn install_local(resource: &Resource, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let globals = lua.globals();
    let push = {
        let state = Arc::clone(&resource.state);
        move |outbound: Outbound| -> mlua::Result<()> {
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 {
                return Err(mlua::Error::runtime("outgoing limit"));
            }
            state.outgoing.push_back(outbound);
            Ok(())
        }
    };
    let (send, owner) = (push.clone(), name.to_owned());
    globals.set(
        "SendNUIMessage",
        lua.create_function(move |lua, data: Value| {
            send(Outbound::NuiMessage {
                target: 0,
                resource: owner.clone(),
                data: lua.from_value(data)?,
            })
        })?,
    )?;
    let (focus, owner) = (push.clone(), name.to_owned());
    globals.set(
        "SetNuiFocus",
        lua.create_function(move |_, (has_focus, cursor): (bool, Option<bool>)| {
            focus(Outbound::NuiFocus {
                target: 0,
                resource: owner.clone(),
                focus: has_focus,
                cursor: cursor.unwrap_or(false),
            })
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), name.to_owned());
    let register = lua.create_function(move |_, (name, handler): (String, Function)| {
        callback_name(&name)?;
        let mut state = state
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        if state.nui.len() >= CALLBACKS && !state.nui.contains_key(&name) {
            return Err(mlua::Error::runtime("NUI callback limit"));
        }
        if state.nui.insert(name.clone(), handler).is_none() {
            state.outgoing.push_back(Outbound::NuiCallback {
                resource: owner.clone(),
                name,
            });
        }
        Ok(())
    })?;
    globals.set("RegisterNUICallback", register.clone())?;
    globals.set("RegisterNuiCallback", register)
}

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime, Side};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn started(script: &str) -> Runtime {
        let files = BTreeMap::from([
            ("manifest.lua".into(), b"server_script 'main.lua'".to_vec()),
            ("main.lua".into(), script.as_bytes().to_vec()),
        ]);
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &CachedResource {
                    info: ResourceInfo {
                        name: "hud".into(),
                        version_hash: version_hash(&files),
                    },
                    files,
                },
                None,
            )
            .unwrap();
        runtime
    }

    #[test]
    fn messages_and_focus_go_to_the_player_named_first() {
        let mut runtime = started(
            r#"
            SendNUIMessage(3, { action = 'open', items = { 1, 2 } })
            SendNUIMessage(-1, 'hello')
            SetNuiFocus(3, true, true)
            SetNuiFocus(3, false)
            "#,
        );
        let out = runtime.drain();
        assert!(
            matches!(&out[0], Outbound::NuiMessage { target: 3, resource, data }
            if resource == "hud" && *data == json!({"action": "open", "items": [1, 2]}))
        );
        assert!(
            matches!(&out[1], Outbound::NuiMessage { target: -1, data, .. } if *data == json!("hello"))
        );
        assert!(matches!(
            &out[2],
            Outbound::NuiFocus {
                target: 3,
                focus: true,
                cursor: true,
                ..
            }
        ));
        assert!(matches!(
            &out[3],
            Outbound::NuiFocus {
                target: 3,
                focus: false,
                cursor: false,
                ..
            }
        ));
    }

    #[test]
    fn a_client_style_call_without_a_player_is_refused_with_the_signature() {
        let mut runtime = Runtime::new(Side::Server);
        let files = BTreeMap::from([
            ("manifest.lua".into(), b"server_script 'main.lua'".to_vec()),
            (
                "main.lua".into(),
                b"SendNUIMessage({ action = 'open' })".to_vec(),
            ),
        ]);
        let error = runtime
            .start(
                &CachedResource {
                    info: ResourceInfo {
                        name: "hud".into(),
                        version_hash: version_hash(&files),
                    },
                    files,
                },
                None,
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("SendNUIMessage"), "{error}");
    }

    #[test]
    fn callbacks_run_with_the_player_as_source_and_answer_once() {
        let mut runtime = started(
            r#"
            RegisterNUICallback('buy', function(data, cb)
                cb({ ok = true, item = data.item, player = source })
                cb('twice')
            end)
            RegisterNUICallback('later', function(data, cb)
                CreateThread(function() Wait(0) cb('done') end)
            end)
            RegisterNUICallback('broken', function(data, cb) error('boom') end)
            "#,
        );
        runtime.nui_callback("hud", "buy", (5, 11), &json!({"item": "medkit"}));
        runtime.nui_callback("hud", "missing", (5, 12), &json!(null));
        runtime.nui_callback("hud", "broken", (5, 13), &json!(null));
        runtime.nui_callback("hud", "later", (5, 14), &json!(null));
        runtime.nui_callback("elsewhere", "buy", (5, 15), &json!(null));
        let replies: Vec<_> = runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::NuiReply {
                    player,
                    id,
                    status,
                    body,
                } => Some((player, id, status, body)),
                _ => None,
            })
            .collect();
        assert_eq!(
            replies[0],
            (
                5,
                11,
                200,
                json!({"ok": true, "item": "medkit", "player": 5})
            )
        );
        assert_eq!((replies[1].1, replies[1].2), (12, 404));
        assert_eq!((replies[2].1, replies[2].2), (13, 500));
        assert_eq!(replies.len(), 3);
        assert!(runtime.errors.iter().any(|e| e.contains("boom")));
        // The thread the callback started answers on a later tick.
        let mut later = Vec::new();
        for tick in 1..4 {
            runtime.tick(
                std::time::Duration::from_millis(tick * 10),
                std::time::Duration::from_millis(5),
            );
            later.extend(runtime.drain());
        }
        assert!(
            matches!(&later[0], Outbound::NuiReply { id: 14, status: 200, body, .. } if *body == json!("done"))
        );
    }
}
