use crate::runtime::{FightRule, Game, Outbound, Resource, ScriptPlayer, Side, State};
use mlua::{Function, LuaSerdeExt, MultiValue, Value};
use romevi_session::resource::Event;
use std::sync::Arc;

pub(crate) fn install(
    resource: &Resource,
    context: (&str, Side),
    game: Option<Arc<dyn Game>>,
    convars: crate::Convars,
    aces: crate::ace::Aces,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let globals = lua.globals();
    let store = Arc::clone(&convars);
    globals.set(
        "GetConvar",
        lua.create_function(move |_, (name, fallback): (String, Option<String>)| {
            let value = store
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .get(&name)
                .cloned();
            Ok(value.or(fallback).unwrap_or_default())
        })?,
    )?;
    globals.set(
        "GetConvarInt",
        lua.create_function(move |_, (name, fallback): (String, Option<i64>)| {
            let value = convars
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .get(&name)
                .and_then(|v| v.trim().parse::<i64>().ok());
            Ok(value.or(fallback).unwrap_or(0))
        })?,
    )?;
    crate::output::install(resource, context.0)?;
    let citizen = lua.create_table()?;
    citizen.set(
        "InvokeNative",
        lua.create_function(|_, _: MultiValue| -> mlua::Result<()> {
            Err(mlua::Error::runtime("native bridge is unavailable"))
        })?,
    )?;
    globals.set("Citizen", citizen)?;
    let name = context.0.to_owned();
    globals.set(
        "GetCurrentResourceName",
        lua.create_function(move |_, ()| Ok(name.clone()))?,
    )?;
    let clock = Arc::clone(&resource.state);
    globals.set(
        "GetGameTimer",
        lua.create_function(move |_, ()| {
            let milliseconds = clock
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .now
                .as_millis();
            i64::try_from(milliseconds).map_err(mlua::Error::external)
        })?,
    )?;
    let owner = context.0.to_owned();
    let state = Arc::clone(&resource.state);
    globals.set(
        "AddEventHandler",
        lua.create_function(move |_, (name, handler): (String, Function)| {
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.handlers.values().map(Vec::len).sum::<usize>() >= 256 {
                return Err(mlua::Error::runtime("handler limit"));
            }
            state.hooked(&owner, crate::HookKind::Event, &name);
            state.handlers.entry(name).or_default().push(handler);
            Ok(())
        })?,
    )?;
    let owner = context.0.to_owned();
    let state = Arc::clone(&resource.state);
    globals.set(
        "RegisterNetEvent",
        lua.create_function(move |_, (name, handler): (String, Option<Function>)| {
            Event::new(&name, Vec::new()).map_err(mlua::Error::external)?;
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.net.len() >= 256 {
                return Err(mlua::Error::runtime("net event limit"));
            }
            state.net.insert(name.clone());
            state.hooked(&owner, crate::HookKind::NetEvent, &name);
            if let Some(handler) = handler {
                state.handlers.entry(name).or_default().push(handler);
            }
            Ok(())
        })?,
    )?;
    for (name, direction) in [
        ("TriggerEvent", 0),
        ("TriggerServerEvent", 1),
        ("TriggerClientEvent", 2),
    ] {
        let state = Arc::clone(&resource.state);
        let side = context.1;
        globals.set(
            name,
            lua.create_function(move |lua, mut values: MultiValue| {
                let name = match values.pop_front() {
                    Some(Value::String(name)) => name.to_str()?.to_owned(),
                    _ => return Err(mlua::Error::runtime("event name required")),
                };
                let target = if direction == 2 {
                    match values.pop_front() {
                        Some(Value::Integer(id)) if id == -1 || id > 0 => id,
                        _ => return Err(mlua::Error::runtime("player target required")),
                    }
                } else {
                    0
                };
                let args = values
                    .into_iter()
                    .map(|v| lua.from_value(v))
                    .collect::<mlua::Result<Vec<serde_json::Value>>>()?;
                let event = Event::new(&name, args).map_err(mlua::Error::external)?;
                let outbound = match (direction, side) {
                    (0, _) => Outbound::Local(event),
                    (1, Side::Client) => Outbound::Server(event),
                    (2, Side::Server) => Outbound::Client { target, event },
                    _ => {
                        return Err(mlua::Error::runtime(
                            "event direction is unavailable on this side",
                        ));
                    }
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() >= 256 {
                    return Err(mlua::Error::runtime("outgoing event limit"));
                }
                state.outgoing.push_back(outbound);
                Ok(())
            })?,
        )?;
    }
    if context.1 == Side::Server {
        crate::api::players(resource, context.0)?;
        crate::api::permissions(resource, context.0, aces)?;
        crate::presence::install(resource)?;
        crate::blasts::install(resource, context.0)?;
        crate::nui::install(resource, context.0)?;
        crate::natives::install(resource, context.0)?;
        crate::profiles::install(resource, context.0)?;
    } else {
        commands(resource)?;
        crate::nui::install_local(resource, context.0)?;
    }
    crate::natives::install_hash(resource)?;
    lua.load(include_str!("vectors.lua"))
        .set_name("=vectors")
        .exec()?;
    if let Some(game) = game {
        crate::natives::install_client(resource, context.0, game)?;
    }
    install_json(lua)
}

/// `json.encode` and `json.decode`.
/// A value as a script sees it: JSON's `null` (and Rust's `None`) is `nil`, at any depth, never
/// mlua's `null` placeholder (a light userdata, which is truthy in Lua). Every value that
/// reaches a script from JSON goes through this: events, page callbacks, natives' answers.
pub fn to_lua<T: serde::Serialize + ?Sized>(lua: &mlua::Lua, value: &T) -> mlua::Result<Value> {
    lua.to_value_with(
        value,
        mlua::SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false),
    )
}

pub(crate) fn install_json(lua: &mlua::Lua) -> mlua::Result<()> {
    let json = lua.create_table()?;
    json.set(
        "encode",
        lua.create_function(|lua, value: Value| {
            serde_json::to_string(&lua.from_value::<serde_json::Value>(value)?)
                .map_err(mlua::Error::external)
        })?,
    )?;
    json.set(
        "decode",
        lua.create_function(|lua, text: String| {
            to_lua(
                lua,
                &serde_json::from_str::<serde_json::Value>(&text).map_err(mlua::Error::external)?,
            )
        })?,
    )?;
    lua.globals().set("json", json)
}

fn players(resource: &Resource, name: &str) -> mlua::Result<()> {
    let name = name.to_owned();
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "GetPlayers",
        lua.create_function(move |_, ()| {
            Ok(state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .players
                .iter()
                .map(|p| p.id)
                .collect::<Vec<_>>())
        })?,
    )?;
    for name in [
        "GetPlayerName",
        "GetPlayerIdentifiers",
        "GetEntityCoords",
        "IsPlayerDead",
    ] {
        let state = Arc::clone(&resource.state);
        lua.globals().set(
            name,
            lua.create_function(move |lua, id: u64| {
                let state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                let player = state.players.iter().find(|p| p.id == id);
                match name {
                    "GetPlayerName" => to_lua(lua, &player.map(|p| &p.name)),
                    "GetPlayerIdentifiers" => to_lua(
                        lua,
                        &player.map(ScriptPlayer::identifiers).unwrap_or_default(),
                    ),
                    "IsPlayerDead" => Ok(player
                        .and_then(|p| p.dead)
                        .map_or(Value::Nil, Value::Boolean)),
                    _ => match player.and_then(|p| p.coords) {
                        Some([x, y, z]) => {
                            // A vector3: `#(GetEntityCoords(a) - GetEntityCoords(b))`.
                            let vector3: mlua::Function = lua.globals().get("vector3")?;
                            vector3.call((x, y, z))
                        }
                        None => Ok(Value::Nil),
                    },
                }
            })?,
        )?;
    }
    // FiveM's: one identifier by its index from 0 (nil past the end), and how many there are.
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "GetPlayerIdentifier",
        lua.create_function(move |_, (id, index): (u64, Option<i64>)| {
            let state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            let index = usize::try_from(index.unwrap_or(0)).ok();
            Ok(state
                .players
                .iter()
                .find(|p| p.id == id)
                .zip(index)
                .and_then(|(player, index)| player.identifiers().into_iter().nth(index)))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "GetNumPlayerIdentifiers",
        lua.create_function(move |_, id: u64| {
            let state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            Ok(state
                .players
                .iter()
                .find(|p| p.id == id)
                .map_or(0, |player| player.identifiers().len()))
        })?,
    )?;
    lua.globals()
        .set("GetPlayerPed", lua.create_function(|_, id: u64| Ok(id))?)?;
    let teleports = Arc::clone(&resource.state);
    lua.globals().set(
        "SetEntityCoords",
        lua.create_function(move |_, (player, x, y, z): (u64, f32, f32, f32)| {
            let coords = [x, y, z];
            if !coords.iter().all(|v| v.is_finite() && v.abs() <= 20000.0) {
                return Err(mlua::Error::runtime("invalid teleport"));
            }
            let mut state = teleports
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 {
                return Err(mlua::Error::runtime("outgoing limit"));
            }
            state
                .outgoing
                .push_back(Outbound::Teleport { player, coords });
            Ok(())
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "IsPlayerAdmin",
        lua.create_function(move |_, id: u64| {
            Ok(state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .players
                .iter()
                .any(|p| p.id == id && p.admin))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "SpawnPlayer",
        lua.create_function(
            move |_, (player, x, y, z, heading): (u64, f32, f32, f32, Option<f32>)| {
                let (position, heading) = ([x, y, z], heading.unwrap_or(0.0));
                if !position.iter().all(|v| v.is_finite() && v.abs() <= 30000.0)
                    || !heading.is_finite()
                    || heading.abs() > std::f32::consts::TAU
                {
                    return Err(mlua::Error::runtime(
                        "invalid spawn: x, y, z within the map and a heading in radians",
                    ));
                }
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() >= 256 {
                    return Err(mlua::Error::runtime("outgoing limit"));
                }
                state.outgoing.push_back(Outbound::Spawn {
                    player,
                    position,
                    heading,
                });
                Ok(())
            },
        )?,
    )?;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "GetPlayerHealth",
        lua.create_function(move |_, id: u64| {
            Ok(state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .players
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.health))
        })?,
    )?;
    // Fight rules: the server's referee takes them in order.
    // Each with the resource's name: its rules go when it stops.
    let fight = |(state, owner): &(Arc<std::sync::Mutex<State>>, String), rule: FightRule| {
        let mut state = state
            .lock()
            .map_err(|error| mlua::Error::runtime(error.to_string()))?;
        if state.outgoing.len() >= 256 {
            return Err(mlua::Error::runtime("outgoing limit"));
        }
        state.outgoing.push_back(Outbound::Fight {
            resource: owner.clone(),
            rule,
        });
        Ok(())
    };
    let state = (Arc::clone(&resource.state), name.clone());
    lua.globals().set(
        "SetWeaponDamage",
        lua.create_function(move |_, (weapon, damage): (Value, Option<f32>)| {
            let weapon = match weapon {
                Value::String(name) => romevi_session::natives::joaat(&name.to_str()?),
                Value::Integer(key) => key as u32,
                Value::Number(key) if key.fract() == 0.0 => key as i64 as u32,
                _ => {
                    return Err(mlua::Error::runtime(
                        "SetWeaponDamage(weapon, damage): a weapon key or WEAPONSPEC_ name",
                    ));
                }
            };
            if damage.is_some_and(|damage| !damage.is_finite() || !(0.0..=1000.0).contains(&damage))
            {
                return Err(mlua::Error::runtime(
                    "SetWeaponDamage: damage from 0 to 1000 points, or nil",
                ));
            }
            fight(&state, FightRule::WeaponDamage { weapon, damage })
        })?,
    )?;
    let state = (Arc::clone(&resource.state), name.clone());
    lua.globals().set(
        "SetFriendlyFire",
        lua.create_function(move |_, enabled: bool| {
            fight(&state, FightRule::FriendlyFire { enabled })
        })?,
    )?;
    let state = (Arc::clone(&resource.state), name.clone());
    lua.globals().set(
        "SetPlayerTeam",
        lua.create_function(move |_, (player, team): (u64, Option<String>)| {
            if team
                .as_ref()
                .is_some_and(|team| team.is_empty() || team.len() > 64)
            {
                return Err(mlua::Error::runtime(
                    "SetPlayerTeam: a team name of 1 to 64 bytes, or nil",
                ));
            }
            fight(&state, FightRule::Team { player, team })
        })?,
    )?;
    let state = (Arc::clone(&resource.state), name.clone());
    lua.globals().set(
        "AddSafeZone",
        lua.create_function(move |_, (name, x, y, z, radius): (String, f32, f32, f32, f32)| {
            let center = [x, y, z];
            if name.is_empty()
                || name.len() > 64
                || !center.iter().all(|v| v.is_finite() && v.abs() <= 30000.0)
                || !radius.is_finite()
                || !(0.0..=10000.0).contains(&radius)
                || radius == 0.0
            {
                return Err(mlua::Error::runtime(
                    "AddSafeZone(name, x, y, z, radius): a name, a place on the map and a radius in metres",
                ));
            }
            fight(&state, FightRule::SafeZone { name, center, radius: Some(radius) })
        })?,
    )?;
    let state = (Arc::clone(&resource.state), name.clone());
    lua.globals().set(
        "RemoveSafeZone",
        lua.create_function(move |_, name: String| {
            fight(
                &state,
                FightRule::SafeZone {
                    name,
                    center: [0.0; 3],
                    radius: None,
                },
            )
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "DespawnPlayer",
        lua.create_function(move |_, player: u64| {
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 {
                return Err(mlua::Error::runtime("outgoing limit"));
            }
            state.outgoing.push_back(Outbound::Despawn { player });
            Ok(())
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "DropPlayer",
        lua.create_function(move |_, (player, reason): (u64, String)| {
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 || reason.len() > 256 {
                return Err(mlua::Error::runtime("drop limit"));
            }
            state.outgoing.push_back(Outbound::Drop { player, reason });
            Ok(())
        })?,
    )?;
    let owner = name.clone();
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "RegisterCommand",
        lua.create_function(
            move |lua,
                  (name, handler, restricted, spec): (
                String,
                Function,
                Option<bool>,
                Option<Value>,
            )| {
                let name = name.trim_start_matches('/').to_owned();
                if name.is_empty()
                    || name.len() > 64
                    || name.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err(mlua::Error::runtime("a command name is one word"));
                }
                // The fourth argument describes it for the console: help, params, options.
                let spec = match spec {
                    None | Some(Value::Nil) => None,
                    Some(value) => {
                        let spec: crate::CommandSpec = lua.from_value(value)?;
                        spec.check().map_err(|why| {
                            mlua::Error::runtime(format!("command {name}: {why}"))
                        })?;
                        Some(spec)
                    }
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.commands.len() >= 64 && !state.commands.contains_key(&name) {
                    return Err(mlua::Error::runtime("command limit"));
                }
                state.hooked(&owner, crate::HookKind::Command, &name);
                state.modern.remove(&name);
                match spec {
                    Some(spec) => state.specs.insert(name.clone(), spec),
                    None => state.specs.remove(&name),
                };
                state
                    .commands
                    .insert(name, (handler, restricted.unwrap_or(false)));
                Ok(())
            },
        )?,
    )
}

/// Server side: ACE checks (`IsPlayerAceAllowed`, `IsPrincipalAceAllowed`, `IsAceAllowed`) and
/// `ExecuteCommand`, which runs a command as the resource's principal `resource.<name>`.
fn permissions(resource: &Resource, name: &str, aces: crate::ace::Aces) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let read = |aces: &crate::ace::Aces| {
        aces.read()
            .map(|guard| guard.clone())
            .map_err(|error| mlua::Error::runtime(error.to_string()))
    };
    let object = |object: String| {
        crate::ace::check_object(&object).map_err(mlua::Error::runtime)?;
        Ok::<_, mlua::Error>(object)
    };
    let (store, state) = (Arc::clone(&aces), Arc::clone(&resource.state));
    lua.globals().set(
        "IsPlayerAceAllowed",
        lua.create_function(move |_, (player, wanted): (Value, String)| {
            let wanted = object(wanted)?;
            let id = match player {
                Value::Integer(id) => u64::try_from(id).ok(),
                Value::Number(id) if id.fract() == 0.0 && id >= 0.0 => Some(id as u64),
                Value::String(id) => id.to_str()?.parse().ok(),
                _ => None,
            };
            let principals = {
                let state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                match state.players.iter().find(|p| Some(p.id) == id) {
                    Some(player) => crate::ace::player_principals(player),
                    None => return Ok(false),
                }
            };
            Ok(read(&store)?.allowed(&principals, &wanted))
        })?,
    )?;
    let store = Arc::clone(&aces);
    lua.globals().set(
        "IsPrincipalAceAllowed",
        lua.create_function(move |_, (principal, wanted): (String, String)| {
            let wanted = object(wanted)?;
            crate::ace::check_principal(&principal).map_err(mlua::Error::runtime)?;
            Ok(read(&store)?.allowed(&[principal], &wanted))
        })?,
    )?;
    let (store, owner) = (Arc::clone(&aces), crate::ace::resource_principal(name));
    lua.globals().set(
        "IsAceAllowed",
        lua.create_function(move |_, wanted: String| {
            let wanted = object(wanted)?;
            Ok(read(&store)?.allowed(std::slice::from_ref(&owner), &wanted))
        })?,
    )?;
    let (state, owner) = (Arc::clone(&resource.state), name.to_owned());
    lua.globals().set(
        "ExecuteCommand",
        lua.create_function(move |_, (text, player): (String, Option<u64>)| {
            let text = text.trim().trim_start_matches('/');
            if text.is_empty() || text.len() > 1023 || text.chars().any(char::is_control) {
                return Err(mlua::Error::runtime(
                    "ExecuteCommand takes one line of up to 1023 characters",
                ));
            }
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 {
                return Err(mlua::Error::runtime("outgoing event limit"));
            }
            state.outgoing.push_back(Outbound::Command {
                resource: owner.clone(),
                line: text.to_owned(),
                player: player.filter(|player| *player != 0),
            });
            Ok(())
        })?,
    )
}

/// Client side: run a command the server's resources registered, as this player.
fn commands(resource: &Resource) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "ExecuteCommand",
        lua.create_function(move |_, text: String| {
            let text = text.trim().trim_start_matches('/');
            if text.is_empty() || text.len() > 1023 || text.chars().any(char::is_control) {
                return Err(mlua::Error::runtime("invalid command"));
            }
            let event = Event::new(COMMAND_EVENT, vec![serde_json::json!(format!("/{text}"))])
                .map_err(mlua::Error::external)?;
            let mut state = state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            if state.outgoing.len() >= 256 {
                return Err(mlua::Error::runtime("outgoing event limit"));
            }
            state.outgoing.push_back(Outbound::Server(event));
            Ok(())
        })?,
    )
}

/// What a client's `ExecuteCommand` sends to the server.
pub const COMMAND_EVENT: &str = "romevi:command";
