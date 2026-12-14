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
    /// What the scripting API ran for a player the resources are told of but whose game is not
    /// ready for in-game functions yet: their runs and what was sent to them, in order, until
    /// the game is ([`Runtime::player_joined`]) or the player leaves.
    waiting: Vec<(u64, Outbound)>,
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
    /// Started by the scripting API (`fn:Run`, `player:Preload`...): it settles and reports
    /// through the class files (`P.fnSettle`, `P.fnReport`), not the old prelude.
    pub api: bool,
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
    /// As [`Run::api`].
    pub api: bool,
    /// Its runs' ids carry [`super::MODERN`].
    pub modern: bool,
}

const PRELUDE: &str = r#"
local define, start, everyone, send, cancel, raise, key, hashOf = ...
local pack, unpack, error, type, setmetatable, getmetatable, pairs, rawget = table.pack, table.unpack, error, type, setmetatable, getmetatable, pairs, rawget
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

-- The scripting API's InGameFunction is the global when the class files made it.
if rawget(_G, 'InGameFunction') == nil then
    function InGameFunction(fn)
        if type(fn) ~= 'function' then error('InGameFunction(function(...) ... end)', 2) end
        return setmetatable({ hash = define(fn) }, Handle)
    end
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
        if type(name) == 'string' and type(value) == 'table' then
            local hash = getmetatable(value) == Handle and value.hash or (hashOf and hashOf(value))
            if hash then found[#found + 1] = { name, hash } end
        end
    end
    return found
end
return settle, report, names, run, Handle
"#;

/// The old API's methods of an in-game function (`fn:run`), which the scripting API's objects
/// keep until the old API is deleted: for the reference's lists (surface.rs).
pub(crate) const LEGACY_HANDLE: &str = "romevi.legacy.handle";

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

/// How a run is started: by the old API or the scripting API, and whether the game hands it
/// the scripting API's values ([`super::MODERN`]).
#[derive(Clone, Copy)]
struct How {
    api: bool,
    modern: bool,
}

const OLD: How = How {
    api: false,
    modern: false,
};

/// Start `function` in `player`'s game: the run's id, and why it ended at once (the player is
/// not in the server).
fn start(
    state: &mut crate::runtime::State,
    owner: &str,
    player: u64,
    function: String,
    args: Vec<serde_json::Value>,
    how: How,
) -> mlua::Result<(u64, Option<String>)> {
    known(state, &function)?;
    let id = if how.modern {
        next_id() | super::MODERN
    } else {
        next_id()
    };
    // A player the resources are told of whose game is not ready yet: the scripting API's run
    // waits for the game. Anyone else is not in the server.
    let ready = state.functions.joined.contains(&player);
    if !ready && !(how.api && state.players.iter().any(|p| p.id == player)) {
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
            api: how.api,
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
    how: How,
) -> mlua::Result<u64> {
    known(state, &function)?;
    let group = next_id();
    state.functions.used = true;
    state.functions.groups.insert(
        group,
        Group {
            function,
            args,
            api: how.api,
            modern: how.modern,
        },
    );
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

/// What the scripting API's in-game functions are built on, in `P` (`api/ingamefunction.lua`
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
            move |lua, (modern, player, function, args): (bool, u64, String, MultiValue)| {
                let args = to_wire(lua, args)?;
                let mut state = locked(&state)?;
                start(
                    &mut state,
                    &owner,
                    player,
                    function,
                    args,
                    How { api: true, modern },
                )
            },
        )?,
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    p.set(
        "fnEveryone",
        lua.create_function(
            move |lua, (modern, function, args): (bool, String, MultiValue)| {
                let args = to_wire(lua, args)?;
                let mut state = locked(&state)?;
                everyone(
                    &mut state,
                    &owner,
                    function,
                    args,
                    How { api: true, modern },
                )
            },
        )?,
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

/// What a script of the scripting API hands a game, as JSON: an empty table is an empty list.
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
    let (owner, shared) = (name.to_owned(), Arc::clone(&resource.state));
    let define = lua
        .create_function(move |lua, function: Function| define(lua, &shared, &owner, &function))?;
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
            start(&mut state, &owner, player, function, args, OLD)
        },
    )?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let everyone = lua.create_function(move |lua, (function, args): (String, MultiValue)| {
        let args = super::to_json(lua, args)?;
        everyone(&mut *locked(&state)?, &owner, function, args, OLD)
    })?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let send = lua.create_function(move |lua, (id, data): (u64, Value)| {
        let data: serde_json::Value = lua.from_value(data)?;
        send(&mut *locked(&state)?, &owner, id, &data)
    })?;
    let (owner, state) = (name.to_owned(), Arc::clone(&resource.state));
    let cancel = lua.create_function(move |_, id: u64| {
        cancel(&mut *locked(&state)?, &owner, id);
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
    // The class files' way to tell their in-game functions from other values, when they ran.
    let p = crate::classes::primitives(lua).ok();
    let hash_of = p
        .as_ref()
        .and_then(|p| p.get::<Option<Function>>("fnHashOf").ok().flatten());
    let (settle, report, names, run, handle): (
        Function,
        Function,
        Function,
        Function,
        mlua::Table,
    ) = lua
        .load(PRELUDE)
        .set_name("=ingame")
        .call((define, start, everyone, send, cancel, raise, key, hash_of))?;
    lua.set_named_registry_value(LEGACY_HANDLE, handle)?;
    if let Some(p) = p {
        p.set("legacyRun", run)?;
    }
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
    let Some(Group {
        function,
        args,
        api,
        modern,
    }) = state.functions.groups.get(&group).cloned()
    else {
        return Ok(());
    };
    if state.functions.runs.len() >= MAX_RUNS {
        return Err(mlua::Error::runtime(format!(
            "a resource has at most {MAX_RUNS} in-game runs going at a time"
        )));
    }
    let task = if modern {
        next_id() | super::MODERN
    } else {
        next_id()
    };
    state.functions.runs.insert(
        task,
        Run {
            player,
            api,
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
const IN_GAME: [&str; 54] = [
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
            let tasks: Vec<(u64, Option<u64>, bool)> = match self.resources.get(&name) {
                Some(resource) => match resource.state.lock() {
                    Ok(mut state) => {
                        state.functions.joined.remove(&player);
                        state
                            .functions
                            .waiting
                            .retain(|(target, _)| *target != player);
                        let tasks: Vec<(u64, Option<u64>, bool)> = state
                            .functions
                            .runs
                            .iter()
                            .filter(|(_, run)| run.player == player)
                            .map(|(task, run)| (*task, run.group, run.api))
                            .collect();
                        for (task, _, _) in &tasks {
                            state.functions.runs.remove(task);
                        }
                        tasks
                    }
                    Err(_) => continue,
                },
                None => continue,
            };
            for (task, group, api) in tasks {
                let why = format!("player {player} left");
                if api {
                    self.settle_api(&name, task, "left", &[serde_json::Value::String(why)]);
                } else if group.is_none() {
                    self.settle(&name, task, Err(&why));
                }
            }
        }
        self.natives_left(player);
    }

    /// A run in `player`'s game ended with `results`.
    pub fn function_done(&mut self, player: u64, task: u64, results: &[serde_json::Value]) {
        match self.take_run(player, task) {
            Some((name, _, true)) => self.settle_api(&name, task, "ok", results),
            Some((name, None, false)) => self.settle(&name, task, Ok(results)),
            _ => {}
        }
    }

    /// A run in `player`'s game failed: the function's error, or a limit. Said on the console
    /// in any case, with the server script's file and line the game's error names.
    pub fn function_failed(&mut self, player: u64, task: u64, error: &str) {
        if error.starts_with(super::LOST) && self.define_again(player, task) {
            return;
        }
        let Some((name, group, api)) = self.take_run(player, task) else {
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
        if api {
            self.settle_api(&name, task, "failed", &[serde_json::Value::String(error)]);
        } else if group.is_none() {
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
                    run.group,
                    run.api,
                    state.functions.report.clone(),
                )
            })
        });
        let Some((name, group, api, report)) = found else {
            return;
        };
        if api {
            self.report_api(&name, (task, group, player), data);
            return;
        }
        let (id, Some(report)) = (group.unwrap_or(task), report) else {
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
                        .filter(|(_, run)| run.api || run.group.is_none())
                        .map(|(task, run)| (task, run.api))
                        .collect::<Vec<_>>(),
                    used,
                )
            }
            Err(_) => return,
        };
        for (task, api) in tasks {
            if api {
                let why = serde_json::Value::String("the resource stopped".to_owned());
                self.settle_api(name, task, "stopped", &[why]);
            } else {
                self.settle(name, task, Err("the resource stopped"));
            }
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

    fn take_run(&mut self, player: u64, task: u64) -> Option<(String, Option<u64>, bool)> {
        self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.functions.runs.get(&task)?.player != player {
                return None;
            }
            let run = state.functions.runs.remove(&task)?;
            Some((name.clone(), run.group, run.api))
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
                args.push_back(crate::api::to_lua(lua, value)?);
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
                    crate::api::to_lua(lua, data)?,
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
