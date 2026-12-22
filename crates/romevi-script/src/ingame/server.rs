// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions on the server: defining them, running them in players' games, and what
//! the games give back. (The module's documentation is in `ingame/mod.rs`.)

use super::{BUILT_IN, LOST, MAX_FUNCTIONS, next_id, source};
use crate::runtime::{Outbound, Resource};
use mlua::{Function, MultiValue, Value};
use romevi_session::packet;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

mod calls;
mod games;

use calls::*;

/// The most runs one resource has going at a time, in all games together.
const MAX_RUNS: usize = 4096;
/// The most packets one resource queues between two server turns.
const QUEUED: usize = 1024;
/// A run's arguments are kept to send it again ([`Runtime::define_again`]) up to this size as
/// JSON; a larger run that a game lacks the function of fails.
const AGAIN: usize = 16 * 1024;
/// The most text a resource's in-game functions are together: what each game is sent at join.
const MAX_SOURCE: usize = 1024 * 1024;

/// A resource's in-game functions and their runs.
#[derive(Default)]
pub(crate) struct Functions {
    /// The resource is in Pluto's compatible mode: a game compiles its functions in it too.
    pub compatible: bool,
    /// The resource is loading: functions may be defined, and what is run waits in `held`
    /// until the games have the definitions.
    pub open: bool,
    /// The resource's scripts as they were compiled, by path.
    pub scripts: Arc<BTreeMap<String, String>>,
    pub defined: Vec<packet::Function>,
    /// The globals each defined function reads and writes, to warn of what a game lacks.
    globals: Vec<(String, super::dump::Globals)>,
    pub runs: BTreeMap<u64, Run>,
    /// Runs for everyone: what each runs, with what.
    pub groups: BTreeMap<u64, Group>,
    held: Vec<Outbound>,
    /// Players whose games have the definitions.
    pub joined: BTreeSet<u64>,
    /// What was run for a player the resources are told of but whose game is not ready for
    /// in-game functions yet: their runs and what was sent to them, in order, until the game is
    /// ([`Runtime::player_joined`]) or the player leaves.
    waiting: Vec<(u64, Outbound)>,
    /// The resource ran something in a game: when it stops, the games are told.
    pub used: bool,
}

impl Functions {
    /// What gives `player`'s game every function of `resource`.
    pub fn definitions(&self, resource: &str, player: u64) -> Vec<Outbound> {
        let define = |function: &packet::Function| Outbound::Define {
            target: player,
            resource: resource.to_owned(),
            function: function.clone(),
            compatible: self.compatible,
        };
        self.defined.iter().map(define).collect()
    }
}

pub(crate) struct Run {
    pub player: u64,
    /// The run for everyone this is a part of.
    pub group: Option<u64>,
    /// What was run (a part of a run for everyone has it in its group): sent again once, after
    /// the definitions, if the game says it lacks the function.
    pub again: Option<(String, Vec<serde_json::Value>)>,
    /// It was sent again.
    pub resent: bool,
}

#[derive(Clone)]
pub(crate) struct Group {
    pub function: String,
    pub args: Vec<serde_json::Value>,
}

fn locked(
    state: &std::sync::Mutex<crate::runtime::State>,
) -> mlua::Result<std::sync::MutexGuard<'_, crate::runtime::State>> {
    state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// Queue `packet`: held while the resource loads, so that the games get the definitions first.
fn queue(state: &mut crate::runtime::State, packet: Outbound) -> mlua::Result<()> {
    if state.functions.open {
        state.functions.held.push(packet);
    } else {
        if state.outgoing.len() >= QUEUED {
            return Err(mlua::Error::runtime(
                "too many in-game runs at once: spread them over Thread.Wait(0)",
            ));
        }
        state.outgoing.push_back(packet);
    }
    Ok(())
}

/// Queue `packet` for `player`'s game, or keep it until that game is ready for in-game
/// functions ([`Functions::waiting`]).
fn to_game(state: &mut crate::runtime::State, player: u64, packet: Outbound) -> mlua::Result<()> {
    if state.functions.joined.contains(&player) {
        return queue(state, packet);
    }
    if state.functions.waiting.len() >= QUEUED {
        return Err(mlua::Error::runtime(
            "too much waits for players' games to be ready: spread it over Thread.Wait(0)",
        ));
    }
    state.functions.waiting.push((player, packet));
    Ok(())
}

/// The run a packet is for.
fn task_of(packet: &Outbound) -> Option<u64> {
    match packet {
        Outbound::Run { task, .. }
        | Outbound::Send { task, .. }
        | Outbound::Cancel { task, .. } => Some(*task),
        _ => None,
    }
}

/// What a run names: a function the resource defined, or one of ROME VI's.
fn known(state: &crate::runtime::State, function: &str) -> mlua::Result<()> {
    if BUILT_IN.contains(&function) || state.functions.defined.iter().any(|f| f.hash == function) {
        Ok(())
    } else {
        Err(mlua::Error::runtime(
            "not an in-game function of this resource",
        ))
    }
}

/// What in-game functions are built on, in `P` (`api/ingamefunction.lua`
/// says what each does).
pub(crate) fn primitives(
    resource: &Resource,
    primitives: &mlua::Table,
    name: &str,
) -> mlua::Result<()> {
    function_calls(resource, primitives, name)?;
    group_task_and_keys(resource, primitives)
}

/// `fnJoined`, `fnDefine`, `fnStart`, `fnEveryone`, `fnSend` and `fnCancel`.
fn function_calls(resource: &Resource, primitives: &mlua::Table, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "fnJoined",
        lua.create_function(move |_, player: u64| {
            Ok(locked(&state)?.functions.joined.contains(&player))
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    primitives.set(
        "fnDefine",
        lua.create_function(move |lua, function: Function| {
            Ok(match define(lua, &state, &owner, &function) {
                Ok(hash) => (Some(hash), None),
                Err(error) => (None, Some(crate::failure::message(&error))),
            })
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    primitives.set(
        "fnStart",
        lua.create_function(
            move |lua, (player, function, args): (u64, String, MultiValue)| {
                let args = to_wire(lua, args)?;
                start(&mut *locked(&state)?, &owner, player, function, args)
            },
        )?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    primitives.set(
        "fnEveryone",
        lua.create_function(move |lua, (function, args): (String, MultiValue)| {
            let args = to_wire(lua, args)?;
            everyone(&mut *locked(&state)?, &owner, function, args)
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    primitives.set(
        "fnSend",
        lua.create_function(move |lua, (id, data): (u64, Value)| {
            let data = one_to_wire(lua, data)?;
            send(&mut *locked(&state)?, &owner, id, &data)
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    primitives.set(
        "fnCancel",
        lua.create_function(move |_, id: u64| {
            cancel(&mut *locked(&state)?, &owner, id);
            Ok(())
        })?,
    )?;
    Ok(())
}

/// `fnGroupTask` and `keyCode`.
fn group_task_and_keys(resource: &Resource, primitives: &mlua::Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "fnGroupTask",
        lua.create_function(move |_, (group, player): (u64, u64)| {
            let state = locked(&state)?;
            Ok(state
                .functions
                .runs
                .iter()
                .find(|(_, run)| run.group == Some(group) && run.player == player)
                .map(|(task, _)| *task))
        })?,
    )?;
    // `fnReportLimit(id, count, milliseconds)`: the run or group `id` takes at most `count`
    // reports in any `milliseconds` from each player's game; `count` nil lifts the limit.
    let state = Arc::clone(&resource.state);
    primitives.set(
        "fnReportLimit",
        lua.create_function(
            move |_, (id, count, milliseconds): (u64, Option<u64>, Option<u64>)| {
                let limit = crate::runtime::rate::Limit::of(count, milliseconds)?;
                locked(&state)?
                    .rates
                    .set(&crate::runtime::rate::run(id), limit);
                Ok(())
            },
        )?,
    )?;
    primitives.set(
        "keyCode",
        lua.create_function(|_, key: Value| {
            Ok(match super::keys::from_lua(&key) {
                Ok(code) => (Some(code), None),
                Err(error) => (None, Some(crate::failure::message(&error))),
            })
        })?,
    )
}

/// The resource starts loading: in-game functions may be defined from `scripts` (its scripts as
/// compiled) until [`finish`].
pub(crate) fn open(resource: &Resource, scripts: BTreeMap<String, String>) -> mlua::Result<()> {
    let mut state = locked(&resource.state)?;
    state.functions.open = true;
    state.functions.compatible = resource.vm.compatible();
    state.functions.scripts = Arc::new(scripts);
    Ok(())
}

/// Start `player`'s part of the run for everyone `group`.
fn begin(
    state: &mut crate::runtime::State,
    resource: &str,
    player: u64,
    group: u64,
) -> mlua::Result<()> {
    let Some(Group { function, args }) = state.functions.groups.get(&group).cloned() else {
        return Ok(());
    };
    if state.functions.runs.len() >= MAX_RUNS {
        return Err(mlua::Error::runtime(format!(
            "a resource has at most {MAX_RUNS} in-game runs going at a time"
        )));
    }
    let task = next_id();
    state.functions.runs.insert(
        task,
        Run {
            player,
            group: Some(group),
            again: None,
            resent: false,
        },
    );
    let packet = Outbound::Run {
        player,
        resource: resource.to_owned(),
        task,
        function,
        args,
    };
    if state.functions.open {
        state.functions.held.push(packet);
    } else {
        state.outgoing.push_back(packet);
    }
    Ok(())
}

/// Names a game knows besides natives and the resource's own, the in-game API's and Lua's: read
/// once from a game's own Lua state ([`crate::surface::in_game`]), so a class added there is
/// known here.
fn in_game() -> mlua::Result<&'static BTreeSet<String>> {
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    if let Some(names) = NAMES.get() {
        return Ok(names);
    }
    let mut names: BTreeSet<String> = crate::surface::in_game()?
        .into_iter()
        .filter(|global| !global.name.contains('.'))
        .map(|global| global.name)
        .collect();
    // The globals' own table, which the list leaves out.
    names.insert("_G".to_owned());
    Ok(NAMES.get_or_init(|| names))
}

/// The resource finished loading: name the functions by the globals that hold them, give the
/// games that have joined the definitions, and send what was run meanwhile. Warnings for the
/// console come back: globals a function reads that the game will not have.
pub(crate) fn finish(resource: &Resource, name: &str) -> mlua::Result<Vec<String>> {
    let lua = &resource.vm.lua;
    let mut held: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(hash_of) = crate::classes::primitives(lua)?.get::<Option<Function>>("fnHashOf")? {
        for pair in lua.globals().pairs::<Value, Value>() {
            let (Value::String(global), value @ Value::Table(_)) = pair? else {
                continue;
            };
            if let Some(hash) = hash_of.call::<Option<String>>(value)? {
                held.entry(hash)
                    .or_default()
                    .push(global.to_str()?.to_owned());
            }
        }
    }
    let mut state = locked(&resource.state)?;
    let functions = &mut state.functions;
    functions.open = false;
    for function in &mut functions.defined {
        let mut names = held.remove(&function.hash).unwrap_or_default();
        names.sort();
        function.names = names;
    }
    let mut known: BTreeSet<&str> = in_game()?.iter().map(String::as_str).collect();
    known.extend(
        functions
            .defined
            .iter()
            .flat_map(|function| function.names.iter().map(String::as_str)),
    );
    known.extend(
        functions
            .globals
            .iter()
            .flat_map(|(_, globals)| globals.writes.iter().map(String::as_str)),
    );
    let mut warnings = Vec::new();
    let mut warned = BTreeSet::new();
    for (place, globals) in &functions.globals {
        for read in globals.reads.keys() {
            if known.contains(read.as_str())
                || romevi_natives::table().find(read).is_some()
                || !warned.insert(read.clone())
            {
                continue;
            }
            warnings.push(format!(
                "{place}: the in-game function reads `{read}`, which a game does not have (it \
                 is nil there): in-game functions see natives, the in-game API, the resource's \
                 other in-game functions and the globals they set themselves"
            ));
        }
    }
    let joined = functions.joined.iter();
    let definitions: Vec<Outbound> = joined
        .flat_map(|player| functions.definitions(name, *player))
        .collect();
    let held = std::mem::take(&mut functions.held);
    functions.globals = Vec::new();
    state.outgoing.extend(definitions);
    state.outgoing.extend(held);
    Ok(warnings)
}
