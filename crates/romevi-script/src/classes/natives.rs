// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Game natives from the server: `player.Native.<Domain>.NAME(...)` runs a native in that
//! player's game, and `player.Native.Await.<Domain>.NAME(...)` waits for what it returned
//! (`api/natives.lua`). The arguments are checked against the table here, where the script can
//! see the mistake.
use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, MultiValue, Value};
use romevi_natives::HANDLE;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// The most calls one resource waits on at a time.
const WAITING: usize = 512;
/// The most calls one resource queues between two server turns.
const QUEUED: usize = 1024;
/// How long a game has to answer.
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);

/// Ids for calls that want an answer; 0 means none is wanted.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A call a script waits on.
pub(crate) struct Waiting {
    pub player: u64,
    pub handler: Function,
    pub native: &'static str,
    pub due: Duration,
}

/// What a waiting call of the scripting API is told when its player left.
const LEFT: &str = "the player left";

/// What the scripting API's natives are built on, in `P` (server: `api/natives.lua`; a game:
/// `ingame/api.lua`).
///
/// - `nativeFind(domain, name)`: the native's hash (as a Lua integer) and its name, or nil and
///   why there is none (`Native.Ped has no SET_PED_ARMOR. Did you mean SET_PED_ARMOUR?`).
/// - `nativeDomain(name)`: whether `Native.<name>` is a domain; `noDomain(name)`: why it is not.
/// - `structGet(hex, size, offset, kind)`: `Native.Struct`'s `Get`, the field read from the
///   struct's bytes (`romevi_natives::struct_get`), or nil and why not.
pub(crate) fn common(lua: &mlua::Lua, primitives: &mlua::Table) -> mlua::Result<()> {
    primitives.set(
        "nativeFind",
        lua.create_function(|_, (domain, name): (String, String)| {
            Ok(match romevi_natives::table().callable(&domain, &name) {
                Ok(native) => (Some(native.hash as i64), Some(native.name.to_owned())),
                Err(why) => (None, Some(why)),
            })
        })?,
    )?;
    primitives.set(
        "nativeDomain",
        lua.create_function(|_, name: String| Ok(romevi_natives::table().domain(&name).is_some()))?,
    )?;
    primitives.set(
        "noDomain",
        lua.create_function(|_, name: String| Ok(romevi_natives::table().no_domain(&name)))?,
    )?;
    primitives.set(
        "structGet",
        lua.create_function(
            |lua, (hex, size, offset, kind): (Option<String>, usize, usize, String)| {
                Ok(
                    match romevi_natives::struct_get(hex.as_deref(), size, offset, &kind) {
                        Ok(value) => (crate::to_lua(lua, &value)?, None),
                        Err(why) => (Value::Nil, Some(why)),
                    },
                )
            },
        )?,
    )
}

/// The wire's arguments of a call of the scripting API: checked against the native's signature,
/// every parameter given.
pub(crate) fn wire(
    lua: &mlua::Lua,
    hash: i64,
    args: MultiValue,
) -> Result<(&'static romevi_natives::Native, Vec<serde_json::Value>), String> {
    let native = romevi_natives::table()
        .by_hash(hash as u64)
        .ok_or_else(|| "not a native of this game build".to_owned())?;
    let given = args
        .into_iter()
        .map(|value| argument(lua, value))
        .collect::<mlua::Result<Vec<serde_json::Value>>>()
        .map_err(|error| format!("{}: {}", native.name, crate::failure::message(&error)))?;
    Ok((native, romevi_natives::prepare_exact(native, &given)?))
}

/// One argument as JSON, as [`crate::from_lua`] has it; the plain ones, nearly all of them, are
/// taken as they are.
fn argument(lua: &mlua::Lua, value: Value) -> mlua::Result<serde_json::Value> {
    match &value {
        Value::Nil => return Ok(serde_json::Value::Null),
        Value::Boolean(yes) => return Ok((*yes).into()),
        Value::Integer(whole) => return Ok((*whole).into()),
        Value::Number(number) => return Ok((*number).into()),
        Value::String(text) => {
            if let Ok(text) = text.to_str() {
                return Ok(serde_json::Value::String(text.to_owned()));
            }
        }
        Value::Table(table) => {
            if let Some(guid) = handle_in(table)? {
                return Ok(serde_json::json!({ HANDLE: guid }));
            }
        }
        _ => {}
    }
    crate::from_lua(lua, value)
}

/// The digits in `{ handle = '…' }`, how `ingame/api.lua` gives a handle; none for a table with
/// anything else in it.
fn handle_in(table: &mlua::Table) -> mlua::Result<Option<String>> {
    let Value::String(guid) = table.raw_get(HANDLE)? else {
        return Ok(None);
    };
    let alone = table.pairs::<Value, Value>().take(2).count() == 1;
    Ok(guid
        .to_str()
        .ok()
        .filter(|_| alone)
        .map(|guid| guid.to_owned()))
}

/// One result as a script gets it, as [`crate::to_lua`] has it; the plain ones are given as they
/// are.
pub(crate) fn result(lua: &mlua::Lua, value: &serde_json::Value) -> mlua::Result<Value> {
    Ok(match value {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(yes) => Value::Boolean(*yes),
        serde_json::Value::String(text) => Value::String(lua.create_string(text)?),
        value => crate::to_lua(lua, value)?,
    })
}

/// The server's half: `nativeCall(player, hash, handler, ...)` sends a call to the player's
/// game; with a `handler`, that function gets the answer: `'ok'` and the results as plain
/// values, `'failed'` and why, or `'left'` and why. False and why when it cannot be sent.
pub(crate) fn primitives(
    resource: &Resource,
    primitives: &mlua::Table,
    name: &str,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    common(lua, primitives)?;
    let (state, owner) = (Arc::clone(&resource.state), name.to_owned());
    primitives.set(
        "nativeCall",
        lua.create_function(
            move |lua, (player, hash, handler, args): (u64, i64, Option<Function>, MultiValue)| {
                let (native, args) = match wire(lua, hash, args) {
                    Ok(found) => found,
                    Err(why) => return Ok((false, Some(why))),
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() >= QUEUED {
                    return Ok((
                        false,
                        Some(format!(
                            "a resource queues at most {QUEUED} natives at once: spread them over Thread.Wait(0)"
                        )),
                    ));
                }
                let id = match handler {
                    Some(handler) => {
                        if state.natives.len() >= WAITING {
                            return Ok((
                                false,
                                Some(format!(
                                    "a resource has at most {WAITING} natives waiting for an answer"
                                )),
                            ));
                        }
                        let id = NEXT.fetch_add(1, Ordering::Relaxed);
                        let due = state.now.saturating_add(PATIENCE);
                        state.natives.insert(
                            id,
                            Waiting {
                                player,
                                handler,
                                native: native.name,
                                due,
                            },
                        );
                        id
                    }
                    None => 0,
                };
                // When the resource stops, the games take back what its natives left.
                state.functions.used = true;
                state.outgoing.push_back(Outbound::Native {
                    target: i64::try_from(player).map_err(mlua::Error::external)?,
                    id,
                    hash: native.hash,
                    args,
                    resource: owner.clone(),
                });
                Ok((true, None))
            },
        )?,
    )
}

impl Runtime {
    /// What a player's game answered a native with: hand it to the script that waits.
    /// Returns whether anyone was waiting for `id` from `player`.
    pub fn native_result(
        &mut self,
        player: u64,
        id: u64,
        error: Option<&str>,
        results: &[serde_json::Value],
    ) -> bool {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.natives.get(&id)?.player != player {
                return None;
            }
            state
                .natives
                .remove(&id)
                .map(|waiting| (name.clone(), waiting))
        });
        let Some((name, waiting)) = found else {
            return false;
        };
        self.count_received(&name);
        self.answer(&name, waiting, error, results);
        true
    }

    /// Tell the scripts whose natives got no answer in time.
    pub(crate) fn expire_natives(&mut self, now: Duration) {
        let mut late = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            let ids: Vec<u64> = state
                .natives
                .iter()
                .filter(|(_, waiting)| waiting.due <= now)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                if let Some(waiting) = state.natives.remove(&id) {
                    late.push((name.clone(), waiting));
                }
            }
        }
        for (name, waiting) in late {
            let why = "the player's game did not answer within 10 seconds";
            self.answer(&name, waiting, Some(why), &[]);
        }
    }

    /// `player` left: the scripting API's calls waiting on their game end quietly (1.8).
    pub(crate) fn natives_left(&mut self, player: u64) {
        let mut gone = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            let ids: Vec<u64> = state
                .natives
                .iter()
                .filter(|(_, waiting)| waiting.player == player)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                if let Some(waiting) = state.natives.remove(&id) {
                    gone.push((name.clone(), waiting));
                }
            }
        }
        for (name, waiting) in gone {
            self.answer(&name, waiting, Some(LEFT), &[]);
        }
    }

    fn answer(
        &mut self,
        name: &str,
        waiting: Waiting,
        error: Option<&str>,
        results: &[serde_json::Value],
    ) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let lua = &resource.vm.lua;
        {
            let result = (|| {
                let mut args = MultiValue::new();
                let (status, text) = match error {
                    Some(LEFT) => ("left", format!("player {} left", waiting.player)),
                    Some(error) => ("failed", format!("{}: {error}", waiting.native)),
                    None => ("ok", String::new()),
                };
                args.push_back(Value::String(lua.create_string(status)?));
                if error.is_some() {
                    args.push_back(Value::String(lua.create_string(text)?));
                } else {
                    for value in results {
                        args.push_back(crate::to_lua(lua, value)?);
                    }
                }
                let thread = lua.create_thread(waiting.handler)?;
                resource.vm.resume(&thread, args).map(drop)
            })();
            if let Err(error) = result {
                self.record(crate::failure::in_handler(
                    name,
                    &format!("native {}", waiting.native),
                    &error,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use serde_json::json;
    use std::{collections::BTreeMap, time::Duration};

    pub(super) fn resource(script: &str) -> CachedResource {
        let files = BTreeMap::from([
            (
                "manifest.toml".to_owned(),
                b"scripts = ['main.lua']".to_vec(),
            ),
            ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ]);
        CachedResource {
            info: ResourceInfo {
                name: "game".into(),
                version_hash: version_hash(&files),
            },
            files,
        }
    }

    /// Player 3 joins: their game is ready for natives, and the running resources are told
    /// they are here (`Player.Get` finds only listed players), as the server does.
    pub(super) fn joined(runtime: &mut Runtime) {
        runtime.player_joined(3);
        runtime.set_players(&[crate::ScriptPlayer {
            id: 3,
            name: "p3".into(),
            identifier: None,
            coords: None,
            dead: None,
            admin: false,
            account: None,
            health: None,
        }]);
    }

    pub(super) const PED: &str = "000000000000000A000000000000000B";

    pub(super) fn started(script: &str) -> Runtime {
        let mut runtime = Runtime::new();
        runtime.start(&resource(script)).unwrap();
        runtime
    }

    #[test]
    fn a_model_is_sent_as_its_64_bit_key_given_its_name_or_key() {
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                local player = Player.Get(3)
                player.Native.Streaming.REQUEST_MODEL('airbus', false)
                player.Native.Streaming.IS_MODEL_VALID(Hash.Model('airbus'))
                player.Native.Streaming.HAS_MODEL_LOADED(0xEEBAE6AD3830E800)
            end)
            "#,
        );
        joined(&mut runtime);
        runtime.drain();
        runtime.command(0, "go", true).unwrap();
        let out = runtime.drain();
        assert_eq!(out.len(), 3, "{out:?}");
        let key = json!(0xEEBA_E6AD_3830_E800u64 as i64);
        for sent in &out {
            let Outbound::Native { args, .. } = sent else {
                panic!("{sent:?}");
            };
            assert_eq!(args[0], key, "{sent:?}");
        }
    }

    #[test]
    fn a_game_that_never_answers_is_given_up_on() {
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                local player = Player.Get(3)
                local ok, why = pcall(player.Native.Await.Player.PLAYER_PED_ID)
                print(tostring(ok) .. ' ' .. why)
            end)
            "#,
        );
        joined(&mut runtime);
        runtime.drain();
        runtime.command(0, "go", true).unwrap();
        runtime.drain();
        runtime.tick(Duration::from_secs(9), Duration::from_millis(50));
        assert!(runtime.drain().is_empty());
        runtime.tick(Duration::from_secs(11), Duration::from_millis(50));
        // The waiting thread goes on at the tick after.
        runtime.tick(Duration::from_millis(11_010), Duration::from_millis(50));
        let out = runtime.drain();
        assert!(
            matches!(&out[0], Outbound::Log { message, .. }
                if message.starts_with("false ") && message.contains("PLAYER_PED_ID: the player's game did not answer")),
            "{out:?}"
        );
    }

    #[test]
    fn out_parameters_and_hashes_have_their_words() {
        let mut runtime = started(
            r#"
            assert(Hash.Of('adder') == 0xB779A091)
            -- A model key is a Lua integer, all 64 bits of it (the literal wraps to the same).
            local key = Hash.Model('airbus')
            assert(math.type(key) == 'integer' and key == 0xEEBAE6AD3830E800 and key < 0)
            assert(Hash.Model('AIRBUS') == key and key ~= Hash.Of('airbus'))
            assert(not pcall(Hash.Model, ''))
            Command.Register('go', function()
                local player = Player.Get(3)
                player.Native.Misc.GET_MODEL_DIMENSIONS(key, Native.Out('vector3'), Native.Out('vector3'))
                player.Native.Misc.GET_MODEL_DIMENSIONS(key, Native.Out(), Native.Out(4))
            end)
            "#,
        );
        assert!(runtime.drain().is_empty());
        joined(&mut runtime);
        runtime.drain();
        runtime.command(0, "go", true).unwrap();
        let sent: Vec<_> = calls(&mut runtime)
            .into_iter()
            .map(|(_, _, args)| args)
            .collect();
        let key = json!(0xEEBA_E6AD_3830_E800u64 as i64);
        assert_eq!(
            sent,
            [
                vec![
                    key.clone(),
                    json!({ "out": "vector3" }),
                    json!({ "out": "vector3" })
                ],
                vec![key, json!({ "out": "int" }), json!({ "out": 4 })],
            ]
        );
    }

    #[test]
    fn an_outfit_item_above_2_53_reaches_the_game_s_cells_unchanged() {
        // Lua → the server's wire → the packet to the game → the cells its handler reads.
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                local player = Player.Get(3)
                local item = (0x44E21C90 << 32) | 0x1234ABCD
                assert(math.type(item) == 'integer' and item > 2^53)
                player.Native.Misc._INSERT_OUTFIT_COLLECTION_ITEM(3, item)
                player.Native.Interior._UPDATE_OUTFIT_COLLECTION_ITEM(3, item)
                player.Native.Misc._FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED(3, item, player, 0)
                -- The top bit set: a negative Lua integer, the same 64 bits.
                player.Native.Misc._INSERT_OUTFIT_COLLECTION_ITEM(3, (0xC4E21C90 << 32) | 1)
            end)
            "#,
        );
        joined(&mut runtime);
        runtime.drain();
        runtime.command(0, "go", true).unwrap();
        let sent = calls(&mut runtime);
        assert_eq!(sent.len(), 4, "{sent:?}");
        let item = (0x44E2_1C90u64 << 32) | 0x1234_ABCD;
        let expected = [
            vec![3, item],
            vec![3, item],
            vec![3, item, 7, 0, 0],
            vec![3, (0xC4E2_1C90u64 << 32) | 1],
        ];
        let mut scratch = romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES);
        for ((_, hash, args), expected) in sent.into_iter().zip(expected) {
            let packet = romevi_session::packet::ToClient::Native {
                id: 0,
                name: format!("0x{hash:016X}"),
                args,
                resource: Some("game".into()),
            };
            let romevi_session::packet::ToClient::Native { name, mut args, .. } =
                romevi_session::packet::ToClient::decode(&packet.encode().unwrap()).unwrap()
            else {
                panic!("not a native");
            };
            // As the game does: player 3 is its ped, entity 7.
            romevi_session::native_args::resolve_handles(&mut args, |_| None, |_| Some(7)).unwrap();
            let native = romevi_natives::table().find(&name).unwrap();
            let call = romevi_natives::marshal(native, &args, &mut scratch).unwrap();
            assert_eq!(call.cells(), expected, "{}", native.name);
        }
    }

    #[test]
    fn a_native_that_takes_a_script_array_is_refused_where_the_script_calls_it() {
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                Player.Get(3).Native.Misc._REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS(3, 1)
            end)
            "#,
        );
        joined(&mut runtime);
        runtime.drain();
        let error = runtime.command(0, "go", true).unwrap_err().to_string();
        assert!(
            error.contains("_REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS is refused"),
            "{error}"
        );
    }

    /// The calls a runtime sent: id, hash, arguments.
    pub(super) fn calls(runtime: &mut Runtime) -> Vec<(u64, u64, Vec<serde_json::Value>)> {
        runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::Native { id, hash, args, .. } => Some((id, hash, args)),
                _ => None,
            })
            .collect()
    }

    pub(super) fn logs(out: &[Outbound]) -> Vec<String> {
        out.iter()
            .filter_map(|out| match out {
                Outbound::Log { message, .. } => Some(message.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_games_are_told_when_a_resource_that_only_ran_natives_stops() {
        let forgets = |runtime: &mut Runtime| {
            runtime.stop("game").unwrap();
            let out = runtime.drain();
            out.iter()
                .any(|out| matches!(out, Outbound::Forget { resource } if resource == "game"))
        };
        let mut quiet = started("print('nothing in any game')");
        joined(&mut quiet);
        assert!(!forgets(&mut quiet));
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                local player = Player.Get(3)
                player.Native.Entity.SET_ENTITY_VISIBLE(player, false)
            end)
            "#,
        );
        joined(&mut runtime);
        runtime.command(0, "go", true).unwrap();
        assert!(forgets(&mut runtime));
    }

    #[test]
    fn the_scripting_api_sends_natives_from_the_player_and_awaits_them_in_the_thread() {
        let mut runtime = started(
            r#"
            local ok, why = pcall(function() return Native.Ped.CLEAR_PED_BLOOD_DAMAGE end)
            print(why)
            Timer.After(0, function()
                local player = Player.Get(3)
                player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
                player.Native.Entity.SET_ENTITY_COORDS_NO_OFFSET(player, Vector3(1, 2, 3), false, false, false, 1.0)
                local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
                print('health ' .. health)
                local ped = player.Native.Await.Player.PLAYER_PED_ID()
                print('same ' .. tostring(ped == player.Native.Await.Player.PLAYER_PED_ID()))
                local at = player.Native.Await.Entity.GET_ENTITY_COORDS(ped, true)
                print(tostring(at) .. ' ' .. tostring(at == Vector3(1, 2, 3.5)))
                local ok, why = pcall(player.Native.Await.Entity.GET_ENTITY_HEALTH, ped)
                print('failed ' .. why)
                player.Native.Await.Entity.GET_ENTITY_HEALTH(ped)
                print('never')
            end)
            "#,
        );
        let out = runtime.drain();
        assert_eq!(
            logs(&out),
            ["game/main.lua:2: natives run in a player's game: use player.Native.Ped.NAME(...), \
              or call it inside an in-game function"
                .to_owned()]
        );
        joined(&mut runtime);
        runtime.drain();
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        let sent = calls(&mut runtime);
        assert_eq!(sent.len(), 3, "{sent:?}");
        // Sent and forgotten: no id. A player is their ped in the game; a Vector3 its fields.
        assert_eq!((sent[0].0, sent[0].1), (0, 0x5A5B_A7E8_701D_D98A));
        assert_eq!(sent[0].2, [json!({ "player": 3 })]);
        assert_eq!(sent[1].2[1], json!({ "x": 1.0, "y": 2.0, "z": 3.0 }));
        assert_ne!(sent[2].0, 0);
        // Another player's game cannot answer for this one; an unknown id is nobody's.
        assert!(!runtime.native_result(4, sent[2].0, None, &[]));
        assert!(!runtime.native_result(3, sent[2].0 + 1000, None, &[]));
        assert!(runtime.native_result(3, sent[2].0, None, &[json!(200)]));
        assert!(!runtime.native_result(3, sent[2].0, None, &[]), "once");
        runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
        let out = runtime.drain();
        assert_eq!(logs(&out), ["health 200"]);
        let answer = |runtime: &mut Runtime, out: &[Outbound], result: serde_json::Value| {
            let Some(Outbound::Native { id, .. }) =
                out.iter().find(|o| matches!(o, Outbound::Native { .. }))
            else {
                panic!("{out:?}");
            };
            assert!(runtime.native_result(3, *id, None, &[result]));
            runtime.tick(Duration::from_millis(30), Duration::from_millis(50));
            runtime.drain()
        };
        let out = answer(&mut runtime, &out, json!(PED));
        let out = answer(&mut runtime, &out, json!(PED));
        assert_eq!(logs(&out), ["same true"]);
        // The handle goes back to the game it came from as its guid.
        let Some(Outbound::Native { args, .. }) =
            out.iter().find(|o| matches!(o, Outbound::Native { .. }))
        else {
            panic!("{out:?}");
        };
        assert_eq!(args[0], json!(PED));
        let out = answer(&mut runtime, &out, json!({ "x": 1.0, "y": 2.0, "z": 3.5 }));
        assert_eq!(logs(&out), ["Vector3(1.0, 2.0, 3.5) true"]);
        let Some(Outbound::Native { id, .. }) =
            out.iter().find(|o| matches!(o, Outbound::Native { .. }))
        else {
            panic!("{out:?}");
        };
        assert!(runtime.native_result(3, *id, Some("the entity is gone"), &[]));
        runtime.tick(Duration::from_millis(40), Duration::from_millis(50));
        let out = runtime.drain();
        assert_eq!(
            logs(&out),
            ["failed game/main.lua:14: GET_ENTITY_HEALTH: the entity is gone"]
        );
        // The player leaves while the thread waits: it ends without an error.
        runtime.player_left(3);
        runtime.tick(Duration::from_millis(50), Duration::from_millis(50));
        let out = runtime.drain();
        assert!(logs(&out).is_empty(), "{out:?} {:?}", runtime.errors);
        assert!(
            out.iter().any(|o| matches!(o, Outbound::Debug { message, .. } if message.contains("player 3 left"))),
            "{out:?} {:?}", runtime.errors
        );
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    #[test]
    fn the_scripting_api_s_mistakes_raise_where_the_script_made_them() {
        for (script, expected) in [
            ("Native.Pedd", "Native has no Pedd. Did you mean Ped?"),
            ("Native.Out('long')", "argument 1 (kind) must be 'int'"),
            ("Native.Out(33)", "a number of cells from 1 to 32"),
            (
                "api_player().Native.Ped.SET_PED_ARMOR(api_player(), 1)",
                "Did you mean SET_PED_ARMOUR?",
            ),
            (
                "api_player().Native.Ped.GET_ENTITY_COORDS(api_player(), true)",
                "GET_ENTITY_COORDS is in Native.Entity",
            ),
            (
                "api_player().Native.Ped.SET_PED_ARMOUR(api_player())",
                "SET_PED_ARMOUR",
            ),
            (
                "api_player().Native.Ped.SET_PED_ARMOUR(Timer.After(1, print), 1)",
                "a Timer cannot be given to a native",
            ),
            (
                "coroutine.wrap(function() api_player().Native.Await.Player.PLAYER_PED_ID() end)()",
                "runs only in a thread",
            ),
            (
                "api_player().Native.Ped:SET_PED_ARMOUR(1)",
                "natives are called with a dot",
            ),
            (
                "api_player().Native.Entity.SET_ENTITY_HEADING(77, 90)",
                "argument 1 (`Entity entity`)",
            ),
            (
                "api_player().Native.Debug.VI_CRASH_NOW_INT(1)",
                "VI_CRASH_NOW_INT is refused",
            ),
        ] {
            let mut runtime = started(&format!(
                "function api_player() return Player.Get(3) end\n\
                 Command.Register('go', function() local _ = {script} end)"
            ));
            joined(&mut runtime);
            runtime.drain();
            let error = runtime.command(0, "go", true).unwrap_err().to_string();
            assert!(
                error.contains(expected) && error.contains("main.lua"),
                "{script}: {error}"
            );
        }
    }
}

#[cfg(test)]
#[path = "natives/struct_tests.rs"]
mod struct_tests;
