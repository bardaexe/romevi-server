// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The calls a server script makes on in-game functions: define, start, send, cancel, and the
//! values that cross to the game.

use super::*;
use crate::runtime::Outbound;
use mlua::{Function, LuaSerdeExt, MultiValue, Value};
use romevi_session::packet;
use std::sync::Arc;

/// Define `function` (a function of the resource's scripts) for the games: its hash.
pub(super) fn define(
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
            MAX_SOURCE / crate::KIB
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
pub(super) fn start(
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
pub(super) fn everyone(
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
pub(super) fn send(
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
pub(super) fn cancel(state: &mut crate::runtime::State, owner: &str, id: u64) {
    state.functions.groups.remove(&id);
    state.rates.forget(&crate::runtime::rate::run(id));
    for (task, player) in targets(state, id) {
        state.functions.runs.remove(&task);
        state.rates.forget(&crate::runtime::rate::run(task));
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

/// What a script hands a game, as JSON: an empty table is an empty list.
pub(super) fn one_to_wire(lua: &mlua::Lua, value: Value) -> mlua::Result<serde_json::Value> {
    lua.from_value(value)
        .map_err(|error| mlua::Error::runtime(crate::failure::message(&error)))
}

pub(super) fn to_wire(lua: &mlua::Lua, values: MultiValue) -> mlua::Result<Vec<serde_json::Value>> {
    values
        .into_iter()
        .map(|value| one_to_wire(lua, value))
        .collect()
}

/// The runs `id` names (one, or those of a run for everyone), with their players.
pub(super) fn targets(state: &crate::runtime::State, id: u64) -> Vec<(u64, u64)> {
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
