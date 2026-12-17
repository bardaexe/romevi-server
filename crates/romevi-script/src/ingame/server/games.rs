// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What players' games give back about in-game functions, and players joining and leaving.

use super::*;
use crate::runtime::{Outbound, Runtime};
use mlua::{Function, IntoLuaMulti, MultiValue, Value};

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
                        state.rates.forget_player(player);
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
            .take(crate::ingame::SHOWN_CHARS)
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
        let Some((name, group)) = found else {
            return;
        };
        let rate = crate::runtime::rate::run;
        // Both the run's own limit and its group's must allow it.
        if !self.within_rate(&name, &rate(task), player)
            || group.is_some_and(|group| !self.within_rate(&name, &rate(group), player))
        {
            return;
        }
        self.report_api(&name, (task, group, player), data);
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
    pub(super) fn define_again(&mut self, player: u64, task: u64) -> bool {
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

    pub(super) fn take_run(&mut self, player: u64, task: u64) -> Option<String> {
        self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.functions.runs.get(&task)?.player != player {
                return None;
            }
            state.functions.runs.remove(&task)?;
            state.rates.forget(&crate::runtime::rate::run(task));
            Some(name.clone())
        })
    }

    /// Settle a run of the scripting API: `P.fnSettle(task, status, ...)`, status `ok` (the
    /// function's results), `failed`, `left` or `stopped` (why).
    pub(super) fn settle_api(
        &mut self,
        name: &str,
        task: u64,
        status: &str,
        values: &[serde_json::Value],
    ) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let lua = &resource.vm.lua;
        let result = (|| {
            let primitives = crate::classes::primitives(lua)?;
            let Some(settle) = primitives.get::<Option<Function>>("fnSettle")? else {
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
    pub(super) fn report_api(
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
            let primitives = crate::classes::primitives(lua)?;
            let Some(report) = primitives.get::<Option<Function>>("fnReport")? else {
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
