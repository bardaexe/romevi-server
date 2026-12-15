// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions on the server: defining them, running them in players' games, and what
//! the games give back. (The module's documentation is in `ingame/mod.rs`.)

use super::{BUILT_IN, MAX_FUNCTIONS, next_id, source};
use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, IntoLuaMulti, LuaSerdeExt, MultiValue, Value};
use romevi_session::{natives, packet};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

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

/// Define `function` (a function of the resource's scripts) for the games: its hash.
fn define(
    lua: &mlua::Lua,
    shared: &std::sync::Mutex<crate::runtime::State>,
    owner: &str,
    function: &Function,
) -> mlua::Result<String> {
    let scripts = {
        let state = locked(shared)?;
        if !state.functions.open {
            return Err(mlua::Error::runtime(
                "in-game functions are defined while the resource loads, at the top level \
                 of a server script",
            ));
        }
        if state.functions.defined.len() >= MAX_FUNCTIONS {
            return Err(mlua::Error::runtime(format!(
                "a resource defines at most {MAX_FUNCTIONS} in-game functions"
            )));
        }
        Arc::clone(&state.functions.scripts)
    };
    let written = source::extract(lua, function, owner, &scripts).map_err(mlua::Error::runtime)?;
    let hash = packet::Function::hash_of(&written.file, written.line, &written.source);
    let mut state = locked(shared)?;
    let total: usize = state.functions.defined.iter().map(|f| f.source.len()).sum();
    if total + written.source.len() > MAX_SOURCE {
        return Err(mlua::Error::runtime(format!(
            "a resource's in-game functions are at most {} KiB of text together",
            MAX_SOURCE / 1024
        )));
    }
    if !state.functions.defined.iter().any(|f| f.hash == hash) {
        let place = format!("{}:{}", written.file, written.line);
        state.functions.globals.push((place, written.globals));
        state.functions.defined.push(packet::Function {
            hash: hash.clone(),
            source: written.source,
            file: written.file,
            line: written.line,
            names: Vec::new(),
        });
    }
    Ok(hash)
}

/// Start `function` in `player`'s game: the run's id, and why it ended at once (the player is
/// not in the server).
fn start(
    state: &mut crate::runtime::State,
    owner: &str,
    player: u64,
    function: String,
    args: Vec<serde_json::Value>,
) -> mlua::Result<(u64, Option<String>)> {
    known(state, &function)?;
    let id = next_id();
    // A player the resources are told of whose game is not ready yet: the run waits for the
    // game. Anyone else is not in the server.
    let ready = state.functions.joined.contains(&player);
    if !ready && !state.players.iter().any(|p| p.id == player) {
        return Ok((id, Some(format!("player {player} is not in the server"))));
    }
    if state.functions.runs.len() >= MAX_RUNS {
        return Err(mlua::Error::runtime(format!(
            "a resource has at most {MAX_RUNS} in-game runs going at a time"
        )));
    }
    let small = serde_json::to_vec(&args).is_ok_and(|bytes| bytes.len() <= AGAIN);
    let again = small.then(|| (function.clone(), args.clone()));
    to_game(
        state,
        player,
        Outbound::Run {
            player,
            resource: owner.to_owned(),
            task: id,
            function,
            args,
        },
    )?;
    state.functions.used = true;
    state.functions.runs.insert(
        id,
        Run {
            player,
            group: None,
            again,
            resent: false,
        },
    );
    Ok((id, None))
}

/// Start `function` in every game, and in the game of each player who joins later: the
/// group's id.
fn everyone(
    state: &mut crate::runtime::State,
    owner: &str,
    function: String,
    args: Vec<serde_json::Value>,
) -> mlua::Result<u64> {
    known(state, &function)?;
    let group = next_id();
    state.functions.used = true;
    state
        .functions
        .groups
        .insert(group, Group { function, args });
    let players: Vec<u64> = state.functions.joined.iter().copied().collect();
    for player in players {
        begin(state, owner, player, group)?;
    }
    Ok(group)
}

/// Hand `data` to run `id`, or to every run of group `id`.
fn send(
    state: &mut crate::runtime::State,
    owner: &str,
    id: u64,
    data: &serde_json::Value,
) -> mlua::Result<()> {
    for (task, player) in targets(state, id) {
        to_game(
            state,
            player,
            Outbound::Send {
                player,
                resource: owner.to_owned(),
                task,
                data: data.clone(),
            },
        )?;
    }
    Ok(())
}

/// Stop run `id`, or every run of group `id` (and start no more of it).
fn cancel(state: &mut crate::runtime::State, owner: &str, id: u64) {
    state.functions.groups.remove(&id);
    for (task, player) in targets(state, id) {
        state.functions.runs.remove(&task);
        // A run still waiting for the game never leaves.
        if !state.functions.joined.contains(&player) {
            state
                .functions
                .waiting
                .retain(|(_, packet)| task_of(packet) != Some(task));
            continue;
        }
        let packet = Outbound::Cancel {
            player,
            resource: owner.to_owned(),
            task,
        };
        if state.functions.open {
            state.functions.held.push(packet);
        } else {
            // A cancel is never refused: the run would go on.
            state.outgoing.push_back(packet);
        }
    }
}

/// What in-game functions are built on, in `P` (`api/ingamefunction.lua`
/// says what each does).
pub(crate) fn primitives(resource: &Resource, p: &mlua::Table, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "fnJoined",
        lua.create_function(move |_, player: u64| {
            Ok(locked(&state)?.functions.joined.contains(&player))
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    p.set(
        "fnDefine",
        lua.create_function(move |lua, function: Function| {
            Ok(match define(lua, &state, &owner, &function) {
                Ok(hash) => (Some(hash), None),
                Err(error) => (None, Some(crate::failure::message(&error))),
            })
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    p.set(
        "fnStart",
        lua.create_function(
            move |lua, (player, function, args): (u64, String, MultiValue)| {
                let args = to_wire(lua, args)?;
                start(&mut *locked(&state)?, &owner, player, function, args)
            },
        )?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    p.set(
        "fnEveryone",
        lua.create_function(move |lua, (function, args): (String, MultiValue)| {
            let args = to_wire(lua, args)?;
            everyone(&mut *locked(&state)?, &owner, function, args)
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    p.set(
        "fnSend",
        lua.create_function(move |lua, (id, data): (u64, Value)| {
            let data = one_to_wire(lua, data)?;
            send(&mut *locked(&state)?, &owner, id, &data)
        })?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    p.set(
        "fnCancel",
        lua.create_function(move |_, id: u64| {
            cancel(&mut *locked(&state)?, &owner, id);
            Ok(())
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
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
    p.set(
        "keyCode",
        lua.create_function(|_, key: Value| {
            Ok(match super::keys::from_lua(&key) {
                Ok(code) => (Some(code), None),
                Err(error) => (None, Some(crate::failure::message(&error))),
            })
        })?,
    )
}

/// What a script hands a game, as JSON: an empty table is an empty list.
fn one_to_wire(lua: &mlua::Lua, value: Value) -> mlua::Result<serde_json::Value> {
    lua.from_value(value)
        .map_err(|error| mlua::Error::runtime(crate::failure::message(&error)))
}

fn to_wire(lua: &mlua::Lua, values: MultiValue) -> mlua::Result<Vec<serde_json::Value>> {
    values
        .into_iter()
        .map(|value| one_to_wire(lua, value))
        .collect()
}

/// The resource starts loading: in-game functions may be defined from `scripts` (its scripts as
/// compiled) until [`finish`].
pub(crate) fn open(resource: &Resource, scripts: BTreeMap<String, String>) -> mlua::Result<()> {
    let mut state = locked(&resource.state)?;
    state.functions.open = true;
    state.functions.scripts = Arc::new(scripts);
    Ok(())
}

/// The runs `id` names (one, or those of a run for everyone), with their players.
fn targets(state: &crate::runtime::State, id: u64) -> Vec<(u64, u64)> {
    match state.functions.runs.get(&id) {
        Some(run) => vec![(id, run.player)],
        None => state
            .functions
            .runs
            .iter()
            .filter(|(_, run)| run.group == Some(id))
            .map(|(task, run)| (*task, run.player))
            .collect(),
    }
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

/// Names a game knows besides natives and the resource's own: the in-game API's and Lua's.
const IN_GAME: [&str; 37] = [
    "Native",
    "Thread",
    "Timer",
    "Key",
    "Nui",
    "Server",
    "Json",
    "Hash",
    "Vector2",
    "Vector3",
    "Vector4",
    "Resource",
    "print",
    "assert",
    "error",
    "ipairs",
    "next",
    "pairs",
    "pcall",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "select",
    "setmetatable",
    "getmetatable",
    "tonumber",
    "tostring",
    "type",
    "xpcall",
    "_G",
    "_VERSION",
    "string",
    "table",
    "math",
    "utf8",
    "coroutine",
];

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
    let mut known: BTreeSet<&str> = IN_GAME.into_iter().collect();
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
                || natives::table().find(read).is_some()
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
    let definitions: Vec<Outbound> = functions
        .joined
        .iter()
        .flat_map(|player| {
            functions.defined.iter().map(|function| Outbound::Define {
                target: *player,
                resource: name.to_owned(),
                function: function.clone(),
            })
        })
        .collect();
    let held = std::mem::take(&mut functions.held);
    functions.globals = Vec::new();
    state.outgoing.extend(definitions);
    state.outgoing.extend(held);
    Ok(warnings)
}

impl Runtime {
    /// `player`'s game is ready for in-game functions (they joined, or reconnected): it gets
    /// every resource's definitions, and its part of each run for everyone.
    pub fn player_joined(&mut self, player: u64) {
        self.joined.insert(player);
        let mut errors = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            if !state.functions.joined.insert(player) {
                continue;
            }
            let definitions: Vec<Outbound> = state
                .functions
                .defined
                .iter()
                .map(|function| Outbound::Define {
                    target: player,
                    resource: name.clone(),
                    function: function.clone(),
                })
                .collect();
            state.outgoing.extend(definitions);
            let groups: Vec<u64> = state.functions.groups.keys().copied().collect();
            for group in groups {
                if let Err(error) = begin(&mut state, name, player, group) {
                    errors.push(format!("{name}: {error}"));
                }
            }
            // What was run for them while their game was not ready, after the definitions.
            let waited: Vec<Outbound> = {
                let (theirs, others) = std::mem::take(&mut state.functions.waiting)
                    .into_iter()
                    .partition(|(target, _)| *target == player);
                state.functions.waiting = others;
                theirs.into_iter().map(|(_, packet)| packet).collect()
            };
            state.outgoing.extend(waited);
        }
        for error in errors {
            self.record(error);
        }
    }

    /// `player`'s game is gone (they left, or reconnected): its runs fail.
    pub fn player_left(&mut self, player: u64) {
        self.joined.remove(&player);
        let names: Vec<String> = self.resources.keys().cloned().collect();
        for name in names {
            let tasks: Vec<u64> = match self.resources.get(&name) {
                Some(resource) => match resource.state.lock() {
                    Ok(mut state) => {
                        state.functions.joined.remove(&player);
                        state
                            .functions
                            .waiting
                            .retain(|(target, _)| *target != player);
                        let tasks: Vec<u64> = state
                            .functions
                            .runs
                            .iter()
                            .filter(|(_, run)| run.player == player)
                            .map(|(task, _)| *task)
                            .collect();
                        for task in &tasks {
                            state.functions.runs.remove(task);
                        }
                        tasks
                    }
                    Err(_) => continue,
                },
                None => continue,
            };
            for task in tasks {
                let why = format!("player {player} left");
                self.settle_api(&name, task, "left", &[serde_json::Value::String(why)]);
            }
        }
        self.natives_left(player);
    }

    /// A run in `player`'s game ended with `results`.
    pub fn function_done(&mut self, player: u64, task: u64, results: &[serde_json::Value]) {
        if let Some(name) = self.take_run(player, task) {
            self.settle_api(&name, task, "ok", results);
        }
    }

    /// A run in `player`'s game failed: the function's error, or a limit. Said on the console
    /// in any case, with the server script's file and line the game's error names.
    pub fn function_failed(&mut self, player: u64, task: u64, error: &str) {
        if error.starts_with(super::LOST) && self.define_again(player, task) {
            return;
        }
        let Some(name) = self.take_run(player, task) else {
            return;
        };
        let error: String = error
            .chars()
            .take(1024)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.record(format!(
            "{name}: an in-game function failed in player {player}'s game: {error}"
        ));
        self.settle_api(&name, task, "failed", &[serde_json::Value::String(error)]);
    }

    /// `Server.Report(data)` in `player`'s game: the player's word, for the task's `OnReport`.
    pub fn function_report(&mut self, player: u64, task: u64, data: &serde_json::Value) {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let state = resource.state.lock().ok()?;
            let run = state.functions.runs.get(&task)?;
            (run.player == player).then(|| (name.clone(), run.group))
        });
        if let Some((name, group)) = found {
            self.report_api(&name, (task, group, player), data);
        }
    }

    /// The resource `name` is stopping: its runs fail, and the games forget its functions.
    pub(crate) fn stop_functions(&mut self, name: &str) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let (tasks, used) = match resource.state.lock() {
            Ok(mut state) => {
                let runs = std::mem::take(&mut state.functions.runs);
                state.functions.groups.clear();
                let used = state.functions.used || !state.functions.defined.is_empty();
                (runs.into_keys().collect::<Vec<_>>(), used)
            }
            Err(_) => return,
        };
        for task in tasks {
            let why = serde_json::Value::String("the resource stopped".to_owned());
            self.settle_api(name, task, "stopped", &[why]);
        }
        if used
            && let Some(resource) = self.resources.get(name)
            && let Ok(mut state) = resource.state.lock()
        {
            state.outgoing.push_back(Outbound::Forget {
                resource: name.to_owned(),
            });
        }
    }

    /// `player`'s game said it lacks the function of its run `task`: whatever lost it, the game
    /// gets the resource's definitions again, then the run, under the same task. Once a run;
    /// false when it was already sent again (the failure stands) or is no run of that game.
    fn define_again(&mut self, player: u64, task: u64) -> bool {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            let functions = &mut state.functions;
            let run = functions
                .runs
                .get_mut(&task)
                .filter(|run| run.player == player && !run.resent)?;
            run.resent = true;
            let (function, args) = match (run.group, run.again.take()) {
                (_, Some(again)) => again,
                (Some(group), None) => {
                    let group = functions.groups.get(&group)?;
                    (group.function.clone(), group.args.clone())
                }
                (None, None) => return None,
            };
            let mut packets: Vec<Outbound> = functions
                .defined
                .iter()
                .map(|function| Outbound::Define {
                    target: player,
                    resource: name.clone(),
                    function: function.clone(),
                })
                .collect();
            packets.push(Outbound::Run {
                player,
                resource: name.clone(),
                task,
                function,
                args,
            });
            packets.push(Outbound::Log {
                resource: name.clone(),
                message: format!(
                    "warning: player {player}'s game did not have this resource's in-game \
                     functions; they were sent again, and the run with them"
                ),
            });
            state.outgoing.extend(packets);
            Some(())
        });
        found.is_some()
    }

    fn take_run(&mut self, player: u64, task: u64) -> Option<String> {
        self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.functions.runs.get(&task)?.player != player {
                return None;
            }
            state.functions.runs.remove(&task)?;
            Some(name.clone())
        })
    }

    /// Settle a run of the scripting API: `P.fnSettle(task, status, ...)`, status `ok` (the
    /// function's results), `failed`, `left` or `stopped` (why).
    fn settle_api(&mut self, name: &str, task: u64, status: &str, values: &[serde_json::Value]) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let lua = &resource.vm.lua;
        let result = (|| {
            let p = crate::classes::primitives(lua)?;
            let Some(settle) = p.get::<Option<Function>>("fnSettle")? else {
                return Ok(());
            };
            let mut args = MultiValue::from_iter([
                Value::Integer(task as i64),
                Value::String(lua.create_string(status)?),
            ]);
            for value in values {
                args.push_back(crate::to_lua(lua, value)?);
            }
            let thread = lua.create_thread(settle)?;
            resource.vm.resume(&thread, args)?;
            if thread.status() == mlua::ThreadStatus::Resumable {
                return Err(mlua::Error::runtime(
                    "promise:Then callbacks cannot wait: start a thread with Thread.Create",
                ));
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.record(crate::failure::in_handler(name, "Task", &error));
        }
    }

    /// `Server.Report(data)` of a run of the scripting API: its task's and its group's
    /// `OnReport` handlers, or a `Key` hook, each as a thread that may wait.
    fn report_api(
        &mut self,
        name: &str,
        (task, group, player): (u64, Option<u64>, u64),
        data: &serde_json::Value,
    ) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let lua = &resource.vm.lua;
        let mut errors = Vec::new();
        let result = (|| {
            let p = crate::classes::primitives(lua)?;
            let Some(report) = p.get::<Option<Function>>("fnReport")? else {
                return Ok(());
            };
            let thread = lua.create_thread(report)?;
            let values = resource.vm.resume(
                &thread,
                (
                    task as i64,
                    group.map(|group| group as i64),
                    player as i64,
                    crate::to_lua(lua, data)?,
                )
                    .into_lua_multi(lua)?,
            )?;
            let Some(Value::Table(list)) = values.front() else {
                return Ok(());
            };
            for entry in list.clone().sequence_values::<mlua::Table>() {
                let entry = entry?;
                let n: usize = entry.get("n")?;
                let args = (1..=n)
                    .map(|index| entry.raw_get::<Value>(index))
                    .collect::<mlua::Result<MultiValue>>()?;
                if let Some(hook) = entry.get::<Option<String>>("hook")? {
                    let (_, mut failed) = crate::classes::fire_hook(resource, name, &hook, args);
                    errors.append(&mut failed);
                    continue;
                }
                let handler: Function = entry.get("fn")?;
                let thread = lua.create_thread(handler)?;
                crate::classes::waitable(lua, &thread)?;
                match resource.vm.resume(&thread, args) {
                    Ok(values) if thread.status() == mlua::ThreadStatus::Resumable => {
                        if let Err(error) =
                            crate::classes::keep_waiting(&resource.state, thread, &values)
                        {
                            errors.push(crate::failure::in_handler(name, "OnReport", &error));
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        errors.push(crate::failure::with_traceback(name, "OnReport", &error));
                    }
                }
            }
            Ok::<(), mlua::Error>(())
        })();
        if let Err(error) = result {
            errors.push(crate::failure::in_handler(name, "OnReport", &error));
        }
        for error in errors {
            self.record(error);
        }
    }
}
