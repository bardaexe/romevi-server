// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's Lua state in the game and the runs in it: compiling, stepping, and what goes
//! in and out of a run.

use super::*;
use crate::runtime::Resource;
use crate::to_lua;
use mlua::{Function, MultiValue, Thread, ThreadStatus, Value};
use romevi_session::packet::{self, Page, ToServer};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The longest name a function of a space may have.
const MAX_NAME: usize = 64;

/// One resource's in-game functions in this game.
pub(super) struct Space {
    /// The resource's name.
    pub(super) name: String,
    pub(super) resource: Resource,
    pub(super) shared: Arc<Mutex<Shared>>,
    /// The game's DUIs, as [`Runner`] has them.
    pub(super) duis: Arc<Mutex<Duis>>,
    /// The game's movies, as [`Runner`] has them.
    pub(super) gfxs: Arc<Mutex<Gfxs>>,
    pub(super) functions: BTreeMap<String, Function>,
    /// Definitions that did not compile here, and why.
    pub(super) broken: BTreeMap<String, String>,
    pub(super) built_in: BTreeMap<String, Function>,
    pub(super) runs: BTreeMap<u64, Run>,
    /// The keys, as [`Runner`] has them.
    pub(super) keys: Arc<Mutex<Keyboard>>,
    /// The run to resume first next frame: the first the budget left out this frame, so that
    /// runs later in the list are not the ones always left out.
    pub(super) resume_from: u64,
}

pub(super) struct Run {
    pub(super) thread: Thread,
    pub(super) due: Duration,
    /// Its arguments, until it first runs.
    pub(super) args: Option<Vec<serde_json::Value>>,
    pub(super) inbox: VecDeque<serde_json::Value>,
    /// The last frame whose keys it has seen ([`Keyboard`]).
    pub(super) seen: u64,
}

impl Run {
    /// Whether a frame at `now` has something to do for it: its wait is over, or a message is
    /// there. Most runs wait, and a waiting one costs its frame nothing.
    fn has_work(&self, now: Duration) -> bool {
        self.due <= now || !self.inbox.is_empty()
    }
}

impl Space {
    pub(super) fn compile(&self, function: &packet::Function) -> mlua::Result<Function> {
        let lua = &self.resource.vm.lua;
        let main = lua
            .load(source::chunk(&function.source, function.line))
            .set_mode(mlua::ChunkMode::Text)
            .set_name(format!("@{}", function.file))
            .into_function()?;
        let thread = lua.create_thread(main)?;
        let made = self.resource.vm.resume(&thread, MultiValue::new())?;
        let Some(Value::Function(compiled)) = made.into_iter().next() else {
            return Err(mlua::Error::runtime("the definition is not a function"));
        };
        for name in &function.names {
            let word = name.bytes().enumerate().all(|(at, byte)| {
                byte == b'_' || byte.is_ascii_alphabetic() || (at > 0 && byte.is_ascii_digit())
            });
            if !word || name.is_empty() || name.len() > MAX_NAME {
                return Err(mlua::Error::runtime(format!("`{name}` is not a name")));
            }
            lua.globals().raw_set(name.as_str(), compiled.clone())?;
        }
        Ok(compiled)
    }

    /// Deliver messages, then resume the runs that are due. `true` when the time ran out
    /// before every run had its turn.
    pub(super) fn step(
        &mut self,
        now: Duration,
        deadline: Instant,
        packets: &mut Vec<ToServer>,
    ) -> bool {
        let ids: Vec<u64> = self
            .runs
            .range(self.resume_from..)
            .chain(self.runs.range(..self.resume_from))
            .filter(|(_, run)| run.has_work(now))
            .map(|(task, _)| *task)
            .collect();
        self.resume_from = 0;
        for task in ids {
            if Instant::now() >= deadline {
                self.resume_from = task;
                return true;
            }
            let outcome = self.turn(task, now);
            if let Some(outcome) = outcome {
                self.runs.remove(&task);
                self.ended(task);
                // What the run reported goes first: the server forgets a run once it ended.
                if let Ok(mut shared) = self.shared.lock() {
                    packets.append(&mut shared.packets);
                }
                packets.push(match outcome {
                    Ok(results) => ToServer::Done { task, results },
                    Err(error) => ToServer::Failed { task, error },
                });
            }
        }
        false
    }

    /// One run's frame. `Some` when it ended.
    fn turn(&mut self, task: u64, now: Duration) -> Option<Result<Vec<serde_json::Value>, String>> {
        let lua = self.resource.vm.lua.clone();
        if let Err(error) = self.messages(&lua, task)? {
            return Some(Err(error));
        }
        let run = self.runs.get_mut(&task)?;
        if run.due > now {
            return None;
        }
        let args = run.args.take();
        let args = match args {
            Some(args) => match args
                .iter()
                .map(|value| self.arriving(value))
                .collect::<mlua::Result<MultiValue>>()
            {
                Ok(args) => args,
                Err(error) => return Some(Err(describe(&error))),
            },
            None => MultiValue::new(),
        };
        let (thread, seen) = self
            .runs
            .get(&task)
            .map(|run| (run.thread.clone(), run.seen))?;
        // The keys since its last turn; after it, this frame's for any other code.
        let frame = self.keys.lock().map_or(0, |mut keys| {
            keys.since = seen;
            keys.frame
        });
        self.set_current(Some(task));
        let result = self.resource.vm.resume(&thread, args);
        self.set_current(None);
        if let Ok(mut keys) = self.keys.lock() {
            keys.since = frame.saturating_sub(1);
        }
        if let Some(run) = self.runs.get_mut(&task) {
            run.seen = frame;
        }
        self.finished(task, now, &thread, result)
    }

    /// Hands a run's messages to the handler it set, before its first frame they wait; the
    /// first handler that fails ends the turn.
    fn messages(&mut self, lua: &mlua::Lua, task: u64) -> Option<Result<(), String>> {
        let run = self.runs.get_mut(&task)?;
        // Messages first, to the handler the run set; before its first frame they wait.
        if run.args.is_none() {
            let handler = self
                .shared
                .lock()
                .ok()
                .and_then(|shared| shared.handlers.get(&task).cloned());
            let messages: Vec<serde_json::Value> = run.inbox.drain(..).collect();
            if let Some(handler) = handler {
                for message in messages {
                    let handled = (|| {
                        let thread = lua.create_thread(handler.clone())?;
                        self.set_current(Some(task));
                        let data = to_lua(lua, &message)?;
                        let result = self
                            .resource
                            .vm
                            .resume(&thread, MultiValue::from_iter([data]));
                        self.set_current(None);
                        result?;
                        if thread.status() == ThreadStatus::Resumable {
                            return Err(mlua::Error::runtime(
                                "a Server.OnMessage handler cannot wait",
                            ));
                        }
                        Ok(())
                    })();
                    if let Err(error) = handled {
                        return Some(Err(describe(&error)));
                    }
                }
            }
        }
        Some(Ok(()))
    }

    /// What a run's step came to: a wait, its results, or its error.
    fn finished(
        &mut self,
        task: u64,
        now: Duration,
        thread: &Thread,
        result: mlua::Result<MultiValue>,
    ) -> Option<Result<Vec<serde_json::Value>, String>> {
        match result {
            Ok(values) if thread.status() == ThreadStatus::Resumable => {
                let delay = match values.front() {
                    Some(Value::Integer(ms)) => u64::try_from(*ms).ok(),
                    None | Some(Value::Nil) => Some(0),
                    _ => None,
                };
                match delay {
                    Some(delay) => {
                        if let Some(run) = self.runs.get_mut(&task) {
                            run.due = now.saturating_add(Duration::from_millis(delay));
                        }
                        None
                    }
                    None => Some(Err(
                        "Thread.Wait takes whole milliseconds, 0 or more".to_owned()
                    )),
                }
            }
            Ok(values) => Some(
                self.leaving(values)
                    .map_err(|error| format!("its results cannot be sent: {}", describe(&error)))
                    .and_then(|results| {
                        let size = serde_json::to_vec(&results).map_or(usize::MAX, |b| b.len());
                        if size > MAX_RESULTS {
                            Err("its results are too large to send".to_owned())
                        } else {
                            Ok(results)
                        }
                    }),
            ),
            Err(error) => Some(Err(describe(&error))),
        }
    }

    /// Run `task` is over: its message handlers, DUIs and game movies go.
    pub(super) fn ended(&self, task: u64) {
        let movies = self
            .gfxs
            .lock()
            .map(|mut gfxs| gfxs.end(&self.name, Some(task)))
            .unwrap_or_default();
        let gone = self
            .duis
            .lock()
            .map(|mut duis| duis.end(&self.name, Some(task)))
            .unwrap_or_default();
        if let Ok(mut shared) = self.shared.lock() {
            shared.handlers.remove(&task);
            // Past the frame's bound too: a DUI left behind would stay in the world.
            shared
                .pages
                .extend(gone.iter().map(|id| Page::DuiDelete { id: *id }));
        }
        let lua = &self.resource.vm.lua;
        if let Ok(primitives) = crate::classes::primitives(lua)
            && let Ok(Some(gone_from_lua)) = primitives.get::<Option<Function>>("duiGone")
        {
            for id in &gone {
                let _ = gone_from_lua.call::<()>(*id);
            }
        }
        if let Ok(primitives) = crate::classes::primitives(lua)
            && let Ok(Some(gone_from_lua)) = primitives.get::<Option<Function>>("gfxGone")
        {
            for id in &movies {
                let _ = gone_from_lua.call::<()>(*id);
            }
        }
        if let Ok(primitives) = crate::classes::primitives(lua)
            && let Ok(Some(ended)) = primitives.get::<Option<Function>>("runEnded")
            && let Ok(thread) = lua.create_thread(ended)
        {
            let _ = self.resource.vm.resume(
                &thread,
                MultiValue::from_iter([Value::Integer(task as i64)]),
            );
        }
    }

    /// A value from the server as the run's code sees it (`P.inward`: vectors, handles).
    pub(super) fn arriving(&self, value: &serde_json::Value) -> mlua::Result<Value> {
        let lua = &self.resource.vm.lua;
        let plain = to_lua(lua, value)?;
        let inward: Function = crate::classes::primitives(lua)?.get("inward")?;
        inward.call(plain)
    }

    /// What a run returned, as JSON: its values go through `P.outward`, which refuses handles.
    pub(super) fn leaving(&self, values: MultiValue) -> mlua::Result<Vec<serde_json::Value>> {
        let lua = &self.resource.vm.lua;
        let outward: Function = crate::classes::primitives(lua)?.get("outward")?;
        values
            .into_iter()
            .map(|value| crate::from_lua(lua, outward.call::<Value>(value)?))
            .collect()
    }

    pub(super) fn set_current(&self, task: Option<u64>) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.current = task;
        }
    }
}
