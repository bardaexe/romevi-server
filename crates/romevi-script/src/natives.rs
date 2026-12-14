//! Game natives from the server: a server script names a native and a player, and that
//! player's game runs it.
//!
//! - `InvokeNative(player, native, ...)`: run it; nothing comes back. `-1`: in every player's
//!   game.
//! - `InvokeNative(player, native, ..., function(ok, ...) end)`: run it and call the function
//!   with what it returned (`ok` true), or with why it could not run (`ok` false).
//! - `AwaitNative(player, native, ...)`: run it and return what it returned; inside
//!   `CreateThread` only, because it waits. An error if the game could not run it.
//! - `NativeOut(kind)`: an argument for a parameter the native writes into; what it wrote
//!   comes back after the native's own result.
//! - `GetHashKey(name)`: the game's 32-bit hash of a name (weapons, groups, controls).
//! - `GetModelKey(name)`: the game's 64-bit key of a vehicle, ped or object model, which model
//!   natives take (they take the name itself too).
//!
//! `native` is any name the table knows, in any spelling (`SET_ENTITY_HEALTH`,
//! `SetEntityHealth`), or its hash as a string (`'0x6C660BB25792A0F9'`). The arguments are
//! checked against the table here, where the script can see the mistake.
use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, LuaSerdeExt, MultiValue, Value};
use romevi_session::natives;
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
    /// The scripting API's `player.Native.Await`: the handler gets `'ok'` and the results as
    /// plain values, `'failed'` and why, or `'left'` and why; the old API's gets `true` and the
    /// results with vectors made, or `false` and why.
    pub raw: bool,
}

/// What a waiting call of the scripting API is told when its player left.
const LEFT: &str = "the player left";

const AWAIT: &str = r#"
local invoke, pack, unpack, select, error = InvokeNative, table.pack, table.unpack, select, error
return function(player, native, ...)
    local count = select('#', ...)
    local args = pack(...)
    local answer
    args[count + 1] = function(...) answer = pack(...) end
    invoke(player, native, unpack(args, 1, count + 1))
    while not answer do Wait(0) end
    if not answer[1] then error(answer[2], 2) end
    return unpack(answer, 2, answer.n)
end
"#;

/// A result as a script sees it: no entity and no value are `nil`, a vector is a `vector3`.
fn to_lua(lua: &mlua::Lua, value: &serde_json::Value) -> mlua::Result<Value> {
    if value.is_null() {
        return Ok(Value::Nil);
    }
    if let Some(object) = value.as_object()
        && object.len() == 3
        && let (Some(x), Some(y), Some(z)) = (
            object.get("x").and_then(serde_json::Value::as_f64),
            object.get("y").and_then(serde_json::Value::as_f64),
            object.get("z").and_then(serde_json::Value::as_f64),
        )
    {
        let vector3: Function = lua.globals().get("vector3")?;
        return vector3.call((x, y, z));
    }
    crate::api::to_lua(lua, value)
}

/// A function that runs `native` in this game with the script's arguments, at once.
fn caller(
    lua: &mlua::Lua,
    native: &'static natives::Native,
    game: Arc<dyn crate::runtime::Game>,
    resource: Arc<str>,
) -> mlua::Result<Function> {
    lua.create_function(move |lua, args: MultiValue| {
        let given = args
            .into_iter()
            .map(|value| lua.from_value(value))
            .collect::<mlua::Result<Vec<serde_json::Value>>>()?;
        let wire = natives::prepare(native, &given).map_err(mlua::Error::runtime)?;
        game.invoke(&resource, native.hash, wire)
            .map_err(|error| {
                // The game's own reasons name the native already.
                if error.starts_with(&format!("{}:", native.name)) {
                    mlua::Error::runtime(error)
                } else {
                    mlua::Error::runtime(format!("{}: {error}", native.name))
                }
            })?
            .iter()
            .map(|value| to_lua(lua, value))
            .collect::<mlua::Result<MultiValue>>()
    })
}

/// In a player's game (legacy client scripts): every native of the table is a global under
/// its name in either spelling (`GetEntityCoords`, `GET_ENTITY_COORDS`), and
/// `Citizen.InvokeNative(hash, ...)` runs one by its hash. They run at once, in this game,
/// and return what the native returned.
pub(crate) fn install_client(
    resource: &Resource,
    name: &str,
    game: Arc<dyn crate::runtime::Game>,
) -> mlua::Result<()> {
    let owner: Arc<str> = Arc::from(name);
    let lua = &resource.vm.lua;
    let citizen: mlua::Table = lua.globals().get("Citizen")?;
    let bridge = Arc::clone(&game);
    let asker = Arc::clone(&owner);
    citizen.set(
        "InvokeNative",
        lua.create_function(move |lua, (hash, args): (Value, MultiValue)| {
            let name = match &hash {
                Value::Integer(hash) => format!("0x{:016X}", *hash as u64),
                Value::String(name) => name.to_string_lossy(),
                _ => return Err(mlua::Error::runtime("a native's hash or name is required")),
            };
            let native = natives::table().find(&name).ok_or_else(|| {
                mlua::Error::runtime(format!("`{name}` is not a native of this game build"))
            })?;
            caller(lua, native, Arc::clone(&bridge), Arc::clone(&asker))?.call::<MultiValue>(args)
        })?,
    )?;
    // A global nobody defined, named like a native, is that native: found once, then a plain
    // global.
    let lookup = lua.create_function(move |lua, (globals, key): (mlua::Table, Value)| {
        let Value::String(key) = key else {
            return Ok(Value::Nil);
        };
        let Ok(name) = key.to_str() else {
            return Ok(Value::Nil);
        };
        // Short names and hashes are not looked up: `i`, `cb`, `_0x12`.
        if name.len() < 4 || name.starts_with("0x") || name.starts_with("_0") {
            return Ok(Value::Nil);
        }
        let Some(native) = natives::table().find(&name) else {
            return Ok(Value::Nil);
        };
        let function = caller(lua, native, Arc::clone(&game), Arc::clone(&owner))?;
        globals.raw_set(key.clone(), function.clone())?;
        Ok(Value::Function(function))
    })?;
    let meta = lua.create_table()?;
    meta.set("__index", lookup)?;
    lua.globals().set_metatable(Some(meta))?;
    Ok(())
}

pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()> {
    let owner = name.to_owned();
    let lua = &resource.vm.lua;
    let globals = lua.globals();
    let state = Arc::clone(&resource.state);
    globals.set(
        "InvokeNative",
        lua.create_function(
            move |lua, (player, name, mut args): (i64, mlua::String, MultiValue)| {
                let name = name.to_str()?;
                let Some(native) = natives::table().find(&name) else {
                    return Err(mlua::Error::runtime(format!(
                        "`{}` is not a native of this game build (docs/natives lists them)",
                        &*name
                    )));
                };
                let handler = match args.back() {
                    Some(Value::Function(_)) => match args.pop_back() {
                        Some(Value::Function(handler)) => Some(handler),
                        _ => None,
                    },
                    _ => None,
                };
                if player != -1 && player <= 0 || handler.is_some() && player == -1 {
                    return Err(mlua::Error::runtime(format!(
                        "a player is required first: InvokeNative(player, '{}', ...); -1 for everyone when no result is wanted",
                        native.name
                    )));
                }
                let given = args
                    .into_iter()
                    .map(|value| lua.from_value(value))
                    .collect::<mlua::Result<Vec<serde_json::Value>>>()?;
                let args = natives::prepare(native, &given).map_err(mlua::Error::runtime)?;
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() >= QUEUED {
                    return Err(mlua::Error::runtime(
                        "too many natives at once: spread them over Wait(0)",
                    ));
                }
                let id = match handler {
                    Some(handler) => {
                        if state.natives.len() >= WAITING {
                            return Err(mlua::Error::runtime(
                                "too many natives are waiting for an answer",
                            ));
                        }
                        let id = NEXT.fetch_add(1, Ordering::Relaxed);
                        let due = state.now.saturating_add(PATIENCE);
                        state.natives.insert(
                            id,
                            Waiting {
                                player: player as u64,
                                handler,
                                native: native.name,
                                due,
                                raw: false,
                            },
                        );
                        id
                    }
                    None => 0,
                };
                state.outgoing.push_back(Outbound::Native {
                    target: player,
                    id,
                    hash: native.hash,
                    args,
                    resource: owner.clone(),
                });
                Ok(())
            },
        )?,
    )?;
    globals.set("AwaitNative", lua.load(AWAIT).eval::<Function>()?)?;
    globals.set(
        "NativeOut",
        lua.create_function(|lua, kind: Value| {
            let out = lua.create_table()?;
            out.set(
                "out",
                match kind {
                    Value::Nil => Value::String(lua.create_string("int")?),
                    other => other,
                },
            )?;
            Ok(out)
        })?,
    )?;
    let citizen: mlua::Table = globals.get("Citizen")?;
    citizen.set(
        "InvokeNative",
        lua.create_function(|_, _: MultiValue| -> mlua::Result<()> {
            Err(mlua::Error::runtime(
                "natives run in a player's game: InvokeNative(player, native, ...) (docs/HOSTING.md, Game natives)",
            ))
        })?,
    )
}

/// What the scripting API's natives are built on, in `P` (server: `api/natives.lua`; a game:
/// `ingame/api.lua`).
///
/// - `nativeFind(domain, name)`: the native's hash (as a Lua integer) and its name, or nil and
///   why there is none (`Native.Ped has no SET_PED_ARMOR. Did you mean SET_PED_ARMOUR?`).
/// - `nativeDomain(name)`: whether `Native.<name>` is a domain; `noDomain(name)`: why it is not.
pub(crate) fn common(lua: &mlua::Lua, p: &mlua::Table) -> mlua::Result<()> {
    p.set(
        "nativeFind",
        lua.create_function(|_, (domain, name): (String, String)| {
            Ok(match natives::table().callable(&domain, &name) {
                Ok(native) => (Some(native.hash as i64), Some(native.name.to_owned())),
                Err(why) => (None, Some(why)),
            })
        })?,
    )?;
    p.set(
        "nativeDomain",
        lua.create_function(|_, name: String| Ok(natives::table().domain(&name).is_some()))?,
    )?;
    p.set(
        "noDomain",
        lua.create_function(|_, name: String| Ok(natives::table().no_domain(&name)))?,
    )
}

/// The wire's arguments of a call of the scripting API: checked against the native's signature,
/// every parameter given.
pub(crate) fn wire(
    lua: &mlua::Lua,
    hash: i64,
    args: MultiValue,
) -> Result<(&'static natives::Native, Vec<serde_json::Value>), String> {
    let native = natives::table()
        .by_hash(hash as u64)
        .ok_or_else(|| "not a native of this game build".to_owned())?;
    let given = args
        .into_iter()
        .map(|value| lua.from_value(value))
        .collect::<mlua::Result<Vec<serde_json::Value>>>()
        .map_err(|error| format!("{}: {}", native.name, crate::failure::message(&error)))?;
    Ok((native, natives::prepare_exact(native, &given)?))
}

/// The server's half: `nativeCall(player, hash, handler, ...)` sends a call to the player's
/// game; with a `handler`, that function gets the answer (`Waiting::raw`). False and why when it
/// cannot be sent.
pub(crate) fn primitives(resource: &Resource, p: &mlua::Table, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    common(lua, p)?;
    let (state, owner) = (Arc::clone(&resource.state), name.to_owned());
    p.set(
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
                                raw: true,
                            },
                        );
                        id
                    }
                    None => 0,
                };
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

/// `GetHashKey` and `GetModelKey`, on both sides and in in-game functions.
pub(crate) fn install_hash(resource: &Resource) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    lua.globals().set(
        "GetHashKey",
        lua.create_function(|_, name: mlua::String| Ok(natives::joaat(&name.to_str()?)))?,
    )?;
    // A Lua integer holds all 64 bits (as `i64`): never a float, which would lose the low ones.
    lua.globals().set(
        "GetModelKey",
        lua.create_function(|_, name: mlua::String| {
            let name = name.to_str()?;
            if name.is_empty() {
                return Err(mlua::Error::runtime("GetModelKey(name): a model's name"));
            }
            Ok(natives::model_key(&name) as i64)
        })?,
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
            let why = if waiting.raw {
                "the player's game did not answer within 10 seconds"
            } else {
                "the player's game did not answer (they left, or it is still loading)"
            };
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
                .filter(|(_, waiting)| waiting.player == player && waiting.raw)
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
        if waiting.raw {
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
                        args.push_back(crate::api::to_lua(lua, value)?);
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
            return;
        }
        let result = (|| {
            let mut args = MultiValue::new();
            match error {
                Some(error) => {
                    args.push_back(Value::Boolean(false));
                    args.push_back(Value::String(
                        lua.create_string(format!("{}: {error}", waiting.native))?,
                    ));
                }
                None => {
                    args.push_back(Value::Boolean(true));
                    for value in results {
                        args.push_back(to_lua(lua, value)?);
                    }
                }
            }
            lua.globals().set("source", waiting.player)?;
            let thread = lua.create_thread(waiting.handler)?;
            resource.vm.resume(&thread, args)?;
            if thread.status() == mlua::ThreadStatus::Resumable {
                return Err(mlua::Error::runtime(
                    "a native's callback must schedule Wait in CreateThread",
                ));
            }
            Ok(())
        })();
        let reset = lua.globals().set("source", 0);
        if let Err(error) = result.and(reset) {
            self.record(crate::failure::in_handler(
                name,
                &format!("native {}", waiting.native),
                &error,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime, Side};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use serde_json::json;
    use std::{collections::BTreeMap, time::Duration};

    fn resource(script: &str) -> CachedResource {
        let files = BTreeMap::from([
            ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
            ("main.lua".into(), script.as_bytes().to_vec()),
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
    fn joined(runtime: &mut Runtime) {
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

    fn started(script: &str) -> Runtime {
        let mut runtime = Runtime::new(Side::Server);
        runtime.start(&resource(script), None).unwrap();
        runtime
    }

    const PED: &str = "000000000000000A000000000000000B";

    // phase 6: delete with the old API
    #[test]
    fn a_native_is_sent_to_the_player_named_first_by_any_spelling() {
        let mut runtime = started(&format!(
            r#"
            InvokeNative(3, 'SET_ENTITY_HEADING', '{PED}', 90)
            InvokeNative(-1, 'SetEntityCoordsNoOffset', nil, 1.5, 2, 3, false, false, false, 1.0)
            InvokeNative(4, '0xBA3B9AE430D463F9', '{PED}', 12.5)
            "#
        ));
        let out = runtime.drain();
        assert_eq!(out.len(), 3);
        let Outbound::Native {
            target,
            id,
            hash,
            args,
            resource,
        } = &out[0]
        else {
            panic!("{:?}", out[0]);
        };
        assert_eq!((*target, *id, *hash), (3, 0, 0xBA3B_9AE4_30D4_63F9));
        assert_eq!(*args, [json!(PED), json!(90.0)]);
        assert_eq!(resource, "game");
        assert!(
            matches!(&out[1], Outbound::Native { target: -1, id: 0, args, .. }
            if args[0].is_null() && args[1] == json!({"x": 1.5, "y": 2.0, "z": 3.0}))
        );
        assert!(
            matches!(&out[2], Outbound::Native { target: 4, hash, .. } if *hash == 0xBA3B_9AE4_30D4_63F9)
        );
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

    // phase 6: delete with the old API
    #[test]
    fn mistakes_are_refused_where_the_script_can_read_them() {
        for (script, expected) in [
            ("InvokeNative(1, 'MAKE_IT_RAIN_MONEY')", "not a native"),
            (
                "InvokeNative('SET_ENTITY_HEADING', 1, 90)",
                "number", // the player comes first
            ),
            (
                "InvokeNative(0, 'SET_ENTITY_HEADING', nil, 90)",
                "a player is required first",
            ),
            (
                "InvokeNative(1, 'SET_ENTITY_HEADING', nil, 90, 1)",
                "takes 2 arguments: void SET_ENTITY_HEADING(Entity entity, float heading)",
            ),
            (
                "InvokeNative(1, 'SET_ENTITY_HEADING', 77, 90)",
                "argument 1 (`Entity entity`)",
            ),
            (
                "InvokeNative(-1, 'GET_ENTITY_HEADING', nil, function() end)",
                "a player is required first",
            ),
            ("InvokeNative(1, 'VI_CRASH_NOW_INT', 1)", "refused"),
            (
                "Citizen.InvokeNative(0x1234, 1)",
                "InvokeNative(player, native, ...)",
            ),
        ] {
            let error = Runtime::new(Side::Server)
                .start(&resource(script), None)
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{script}: {error}");
        }
    }

    // phase 6: delete with the old API (the new form's answers are tested below, in
    // `the_scripting_api_sends_natives_from_the_player_and_awaits_them_in_the_thread`)
    #[test]
    fn results_reach_the_callback_and_the_waiting_thread() {
        let mut runtime = started(&format!(
            r#"
            InvokeNative(3, 'GET_ENTITY_COORDS', '{PED}', true, function(ok, coords)
                print(('callback %s %.1f %.1f %.1f for %d'):format(tostring(ok), coords.x, coords.y, coords.z, source))
            end)
            CreateThread(function()
                local heading = AwaitNative(3, 'GetEntityHeading', '{PED}')
                print('heading ' .. heading)
                local ped = AwaitNative(3, 'PLAYER_PED_ID')
                print('ped ' .. tostring(ped))
                local ok, why = pcall(AwaitNative, 3, 'GET_ENTITY_HEADING', ped)
                print('failed ' .. tostring(ok) .. ' ' .. why)
            end)
            "#
        ));
        let sent = |runtime: &mut Runtime| -> Vec<(u64, u64)> {
            runtime
                .drain()
                .into_iter()
                .filter_map(|out| match out {
                    Outbound::Native { id, hash, .. } => Some((id, hash)),
                    _ => None,
                })
                .collect()
        };
        let logged = |runtime: &mut Runtime| -> Vec<String> {
            runtime
                .drain()
                .into_iter()
                .filter_map(|out| match out {
                    Outbound::Log { message, .. } => Some(message),
                    _ => None,
                })
                .collect()
        };
        let calls = sent(&mut runtime);
        assert_eq!(calls.len(), 1);
        assert_ne!(calls[0].0, 0);
        // Another player's game cannot answer for this one; an unknown id is nobody's.
        assert!(!runtime.native_result(4, calls[0].0, None, &[]));
        assert!(!runtime.native_result(3, calls[0].0 + 1000, None, &[]));
        assert!(runtime.native_result(
            3,
            calls[0].0,
            None,
            &[json!({"x": 1.0, "y": 2.0, "z": 3.5})]
        ));
        assert!(!runtime.native_result(3, calls[0].0, None, &[]), "once");
        assert_eq!(logged(&mut runtime), ["callback true 1.0 2.0 3.5 for 3"]);

        // The thread: each AwaitNative sends, waits and goes on with the answer.
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        let calls = sent(&mut runtime);
        assert_eq!(calls.len(), 1);
        runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
        assert!(runtime.native_result(3, calls[0].0, None, &[json!(271.5)]));
        runtime.tick(Duration::from_millis(30), Duration::from_millis(50));
        let out = runtime.drain();
        assert!(
            matches!(&out[0], Outbound::Log { message, .. } if message == "heading 271.5"),
            "{out:?}"
        );
        let Some(Outbound::Native { id, .. }) = out.get(1) else {
            panic!("{out:?}");
        };
        // No entity is nil; handing nil on is fine, and a refusal from the game is an error.
        assert!(runtime.native_result(3, *id, None, &[json!(null)]));
        runtime.tick(Duration::from_millis(40), Duration::from_millis(50));
        let out = runtime.drain();
        assert!(matches!(&out[0], Outbound::Log { message, .. } if message == "ped nil"));
        let Some(Outbound::Native { id, .. }) = out.get(1) else {
            panic!("{out:?}");
        };
        assert!(runtime.native_result(3, *id, Some("this game build has no such native"), &[]));
        runtime.tick(Duration::from_millis(50), Duration::from_millis(50));
        let logs = logged(&mut runtime);
        assert_eq!(logs.len(), 1);
        assert!(
            logs[0].starts_with("failed false")
                && logs[0].contains("GET_ENTITY_HEADING: this game build has no such native"),
            "{logs:?}"
        );
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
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

    /// The calls a runtime sent: id, hash, arguments.
    fn calls(runtime: &mut Runtime) -> Vec<(u64, u64, Vec<serde_json::Value>)> {
        runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::Native { id, hash, args, .. } => Some((id, hash, args)),
                _ => None,
            })
            .collect()
    }

    fn logs(out: &[Outbound]) -> Vec<String> {
        out.iter()
            .filter_map(|out| match out {
                Outbound::Log { message, .. } => Some(message.clone()),
                _ => None,
            })
            .collect()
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
