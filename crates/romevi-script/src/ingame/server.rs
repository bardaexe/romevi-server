//! In-game functions on the server: defining them, running them in players' games, and what
//! the games give back. (The module's documentation is in `ingame/mod.rs`.)

use super::{BUILT_IN, MAX_FUNCTIONS, next_id, source};
use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, MultiValue, Value};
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
    /// Events raised for players by key mappings: name, player.
    pub raised: Vec<(String, u64)>,
    /// The prelude's: settle(id, ok, ...), report(id, player, data), names().
    pub settle: Option<Function>,
    pub report: Option<Function>,
    names: Option<Function>,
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

const PRELUDE: &str = r#"
local define, start, everyone, send, cancel, raise, key = ...
local pack, unpack, error, type, setmetatable, getmetatable, pairs = table.pack, table.unpack, error, type, setmetatable, getmetatable, pairs
local tasks, groups = {}, {}

local Task = {}
Task.__index = Task
local function finish(task, ok, ...)
    if task.state ~= 'running' then return end
    tasks[task.id] = nil
    task.state = ok and 'done' or 'failed'
    task.results = pack(...)
    local callbacks = task.callbacks
    task.callbacks = nil
    for i = 1, #callbacks do callbacks[i](ok, ...) end
end
function Task:await()
    while self.state == 'running' do Wait(0) end
    if self.state == 'failed' then error(self.results[1], 2) end
    return unpack(self.results, 1, self.results.n)
end
function Task:onDone(callback)
    if self.state == 'running' then
        self.callbacks[#self.callbacks + 1] = callback
    else
        callback(self.state == 'done', unpack(self.results, 1, self.results.n))
    end
    return self
end
function Task:onReport(callback) self.reported = callback return self end
function Task:send(data)
    if self.state == 'running' then send(self.id, data) end
    return self
end
function Task:cancel()
    if self.state == 'running' then
        cancel(self.id)
        finish(self, false, 'cancelled')
    end
end

local Everyone = {}
Everyone.__index = Everyone
function Everyone:onReport(callback) self.reported = callback return self end
function Everyone:send(data)
    if self.running then send(self.id, data) end
    return self
end
function Everyone:cancel()
    if self.running then
        self.running = false
        groups[self.id] = nil
        cancel(self.id)
    end
end

local function run(name, player, ...)
    if player == -1 then
        local group = setmetatable({ id = everyone(name, ...), running = true }, Everyone)
        groups[group.id] = group
        return group
    end
    local id, why = start(player, name, ...)
    local task = setmetatable({ id = id, player = player, state = 'running', callbacks = {} }, Task)
    tasks[id] = task
    if why then finish(task, false, why) end
    return task
end

local Handle = {}
Handle.__index = Handle
Handle.__call = function()
    error("an in-game function runs in a player's game: fn:run(player, ...)", 2)
end
function Handle:run(player, ...) return run(self.hash, player, ...) end

function InGameFunction(fn)
    if type(fn) ~= 'function' then error('InGameFunction(function(...) ... end)', 2) end
    return setmetatable({ hash = define(fn) }, Handle)
end
function Preload(player, what) return run('romevi:preload', player, what) end
function DisableControls(player, controls, pad)
    return run('romevi:controls', player, controls, pad or 0)
end
function RegisterKeyMapping(name, description, mapper, default)
    key(name, mapper, default)
    local group = run('romevi:keys', -1, { mapper = mapper, key = default })
    group:onReport(function(player, down)
        if name:sub(1, 1) == '+' then
            raise((down and '+' or '-') .. name:sub(2), player)
        elseif down then
            raise(name, player)
        end
    end)
    return group
end

local function settle(id, ok, ...)
    local task = tasks[id]
    if task then finish(task, ok, ...) end
end
local function report(id, player, data)
    local task = tasks[id] or groups[id]
    if task and task.reported then
        if task.player then task.reported(data) else task.reported(player, data) end
    end
end
local function names()
    local found = {}
    for name, value in pairs(_G) do
        if type(name) == 'string' and type(value) == 'table' and getmetatable(value) == Handle then
            found[#found + 1] = { name, value.hash }
        end
    end
    return found
end
return settle, report, names
"#;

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
                "too many in-game runs at once: spread them over Wait(0)",
            ));
        }
        state.outgoing.push_back(packet);
    }
    Ok(())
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

/// `InGameFunction` and the rest, in a server resource. `scripts` are its scripts as compiled.
pub(crate) fn install(
    resource: &Resource,
    name: &str,
    scripts: BTreeMap<String, String>,
) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    {
        let mut state = locked(&resource.state)?;
        state.functions.open = true;
        state.functions.scripts = Arc::new(scripts);
    }
    let owner = name.to_owned();
    let state = Arc::clone(&resource.state);
    let define = lua.create_function(move |lua, function: Function| {
        let scripts = {
            let state = locked(&state)?;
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
        let written =
            source::extract(lua, &function, &owner, &scripts).map_err(mlua::Error::runtime)?;
        let hash = packet::Function::hash_of(&written.file, written.line, &written.source);
        let mut state = locked(&state)?;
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
    })?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let start = lua.create_function(
        move |lua, (player, function, args): (i64, String, MultiValue)| {
            let args = super::to_json(lua, args)?;
            let mut state = locked(&state)?;
            known(&state, &function)?;
            let Some(player) = u64::try_from(player).ok().filter(|player| *player > 0) else {
                return Err(mlua::Error::runtime(
                    "a player is required: fn:run(player, ...); -1 runs it for everyone",
                ));
            };
            let id = next_id();
            if !state.functions.joined.contains(&player) {
                return Ok((id, Some(format!("player {player} is not in the server"))));
            }
            if state.functions.runs.len() >= MAX_RUNS {
                return Err(mlua::Error::runtime(format!(
                    "a resource has at most {MAX_RUNS} in-game runs going at a time"
                )));
            }
            let small = serde_json::to_vec(&args).is_ok_and(|bytes| bytes.len() <= AGAIN);
            let again = small.then(|| (function.clone(), args.clone()));
            queue(
                &mut state,
                Outbound::Run {
                    player,
                    resource: owner.clone(),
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
        },
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let everyone = lua.create_function(move |lua, (function, args): (String, MultiValue)| {
        let args = super::to_json(lua, args)?;
        let mut state = locked(&state)?;
        known(&state, &function)?;
        let group = next_id();
        state.functions.used = true;
        state.functions.groups.insert(
            group,
            Group {
                function: function.clone(),
                args: args.clone(),
            },
        );
        let players: Vec<u64> = state.functions.joined.iter().copied().collect();
        for player in players {
            begin(&mut state, &owner, player, group)?;
        }
        Ok(group)
    })?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let send = lua.create_function(move |lua, (id, data): (u64, Value)| {
        let data: serde_json::Value = mlua::LuaSerdeExt::from_value(lua, data)?;
        let mut state = locked(&state)?;
        for (task, player) in targets(&state, id) {
            queue(
                &mut state,
                Outbound::Send {
                    player,
                    resource: owner.clone(),
                    task,
                    data: data.clone(),
                },
            )?;
        }
        Ok(())
    })?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let cancel = lua.create_function(move |_, id: u64| {
        let mut state = locked(&state)?;
        state.functions.groups.remove(&id);
        for (task, player) in targets(&state, id) {
            state.functions.runs.remove(&task);
            let packet = Outbound::Cancel {
                player,
                resource: owner.clone(),
                task,
            };
            if state.functions.open {
                state.functions.held.push(packet);
            } else {
                // A cancel is never refused: the run would go on.
                state.outgoing.push_back(packet);
            }
        }
        Ok(())
    })?;
    let state = Arc::clone(&resource.state);
    let raise = lua.create_function(move |_, (event, player): (String, u64)| {
        let mut state = locked(&state)?;
        if state.functions.raised.len() < 256 {
            state.functions.raised.push((event, player));
        }
        Ok(())
    })?;
    let key = lua.create_function(
        |_, (name, mapper, key): (String, String, Value)| -> mlua::Result<()> {
            let word = name.strip_prefix('+').unwrap_or(&name);
            if word.is_empty()
                || word.len() > 64
                || !word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.'))
            {
                return Err(mlua::Error::runtime(
                    "RegisterKeyMapping: the command is 1 to 64 letters, digits, `:`, `_`, `-` \
                     or `.`, with a `+` first for a press and release pair",
                ));
            }
            if !matches!(mapper.as_str(), "keyboard" | "mouse_button") {
                return Err(mlua::Error::runtime(
                    "RegisterKeyMapping: the mapper is 'keyboard' or 'mouse_button'",
                ));
            }
            super::keys::from_lua(&key).map(|_| ())
        },
    )?;
    let (settle, report, names): (Function, Function, Function) = lua
        .load(PRELUDE)
        .set_name("=ingame")
        .call((define, start, everyone, send, cancel, raise, key))?;
    let mut state = locked(&resource.state)?;
    state.functions.settle = Some(settle);
    state.functions.report = Some(report);
    state.functions.names = Some(names);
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

/// Names a game knows besides natives and the resource's own: Lua's and the in-game API's.
const IN_GAME: [&str; 42] = [
    "assert",
    "error",
    "ipairs",
    "next",
    "pairs",
    "pcall",
    "print",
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
    "json",
    "Wait",
    "Citizen",
    "OnMessage",
    "Report",
    "IsKeyDown",
    "IsKeyJustPressed",
    "IsKeyJustReleased",
    "SendNUIMessage",
    "SetNuiFocus",
    "RegisterNUICallback",
    "GetGameTimer",
    "GetHashKey",
    "GetModelKey",
    "GetCurrentResourceName",
    "vector3",
    "vector2",
];

/// The resource finished loading: name the functions by the globals that hold them, give the
/// games that have joined the definitions, and send what was run meanwhile. Warnings for the
/// console come back: globals a function reads that the game will not have.
pub(crate) fn finish(resource: &Resource, name: &str) -> mlua::Result<Vec<String>> {
    let names = locked(&resource.state)?.functions.names.clone();
    let mut held: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(names) = names {
        for pair in names.call::<Vec<Vec<String>>>(())? {
            if let [name, hash] = pair.as_slice() {
                held.entry(hash.clone()).or_default().push(name.clone());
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
                || read.starts_with("vector")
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
            let tasks: Vec<(u64, Option<u64>)> = match self.resources.get(&name) {
                Some(resource) => match resource.state.lock() {
                    Ok(mut state) => {
                        state.functions.joined.remove(&player);
                        let tasks: Vec<(u64, Option<u64>)> = state
                            .functions
                            .runs
                            .iter()
                            .filter(|(_, run)| run.player == player)
                            .map(|(task, run)| (*task, run.group))
                            .collect();
                        for (task, _) in &tasks {
                            state.functions.runs.remove(task);
                        }
                        tasks
                    }
                    Err(_) => continue,
                },
                None => continue,
            };
            for (task, group) in tasks {
                if group.is_none() {
                    self.settle(&name, task, Err(&format!("player {player} left")));
                }
            }
        }
    }

    /// A run in `player`'s game ended with `results`.
    pub fn function_done(&mut self, player: u64, task: u64, results: &[serde_json::Value]) {
        if let Some((name, None)) = self.take_run(player, task) {
            self.settle(&name, task, Ok(results));
        }
    }

    /// A run in `player`'s game failed: the function's error, or a limit. Said on the console
    /// in any case, with the server script's file and line the game's error names.
    pub fn function_failed(&mut self, player: u64, task: u64, error: &str) {
        if error.starts_with(super::LOST) && self.define_again(player, task) {
            return;
        }
        let Some((name, group)) = self.take_run(player, task) else {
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
        if group.is_none() {
            self.settle(&name, task, Err(&error));
        }
    }

    /// `Report(data)` in `player`'s game: the player's word, for the task's `onReport`.
    pub fn function_report(&mut self, player: u64, task: u64, data: &serde_json::Value) {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let state = resource.state.lock().ok()?;
            let run = state.functions.runs.get(&task)?;
            (run.player == player).then(|| {
                (
                    name.clone(),
                    run.group.unwrap_or(task),
                    state.functions.report.clone(),
                )
            })
        });
        let Some((name, id, Some(report))) = found else {
            return;
        };
        let Some(resource) = self.resources.get(&name) else {
            return;
        };
        let lua = &resource.vm.lua;
        let result = (|| {
            let data = super::to_lua(lua, data)?;
            let thread = lua.create_thread(report)?;
            resource.vm.resume(
                &thread,
                MultiValue::from_iter([
                    Value::Integer(id as i64),
                    Value::Integer(player as i64),
                    data,
                ]),
            )?;
            if thread.status() == mlua::ThreadStatus::Resumable {
                return Err(mlua::Error::runtime(
                    "onReport handlers must schedule Wait in CreateThread",
                ));
            }
            Ok(())
        })();
        let raised = resource
            .state
            .lock()
            .map(|mut state| std::mem::take(&mut state.functions.raised))
            .unwrap_or_default();
        if let Err(error) = result {
            self.record(crate::failure::in_handler(&name, "onReport", &error));
        }
        for (name, player) in raised {
            // Raised here on the server, never sent: `+name` is a fine name for it.
            let event = romevi_session::resource::Event {
                name,
                args: Vec::new(),
            };
            self.lifecycle(&event, player);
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
                (
                    runs.into_iter()
                        .filter(|(_, run)| run.group.is_none())
                        .map(|(task, _)| task)
                        .collect::<Vec<_>>(),
                    used,
                )
            }
            Err(_) => return,
        };
        for task in tasks {
            self.settle(name, task, Err("the resource stopped"));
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

    fn take_run(&mut self, player: u64, task: u64) -> Option<(String, Option<u64>)> {
        self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.functions.runs.get(&task)?.player != player {
                return None;
            }
            let run = state.functions.runs.remove(&task)?;
            Some((name.clone(), run.group))
        })
    }

    /// Settle task `task` of resource `name`: its `await` returns, its `onDone` callbacks run.
    fn settle(&mut self, name: &str, task: u64, outcome: Result<&[serde_json::Value], &str>) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let Some(settle) = resource
            .state
            .lock()
            .ok()
            .and_then(|state| state.functions.settle.clone())
        else {
            return;
        };
        let lua = &resource.vm.lua;
        let result = (|| {
            let mut args = MultiValue::from_iter([Value::Integer(task as i64)]);
            match outcome {
                Ok(results) => {
                    args.push_back(Value::Boolean(true));
                    for value in results {
                        args.push_back(super::to_lua(lua, value)?);
                    }
                }
                Err(error) => {
                    args.push_back(Value::Boolean(false));
                    args.push_back(Value::String(lua.create_string(error)?));
                }
            }
            let thread = lua.create_thread(settle)?;
            resource.vm.resume(&thread, args)?;
            if thread.status() == mlua::ThreadStatus::Resumable {
                return Err(mlua::Error::runtime(
                    "onDone callbacks must schedule Wait in CreateThread",
                ));
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.record(crate::failure::in_handler(name, "onDone", &error));
        }
    }
}
