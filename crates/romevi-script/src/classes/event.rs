// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Hooks and events (`api/event.lua`, `api/handler.lua`): firing them from Rust, each handler
//! as a thread of its own.

use super::*;
use crate::{
    exports::Transfer,
    runtime::{Outbound, Resource, Runtime},
};
use mlua::{Function, Lua, MultiValue, Table, Thread, ThreadStatus, Value};

/// What the handlers of a hook that asks said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// One refused (returned `false`) or cancelled (`Event.Cancel`).
    pub refused: bool,
    /// One agreed: it returned `true`.
    pub agreed: bool,
}

impl Said {
    /// What these handlers and `other`'s said together.
    fn with(self, other: Self) -> Self {
        Self {
            refused: self.refused | other.refused,
            agreed: self.agreed | other.agreed,
        }
    }
}

/// Run the handlers of hook `id` in one resource with `args`: what they said, and the errors to
/// log.
pub(crate) fn fire_hook(
    resource: &Resource,
    owner: &str,
    id: &str,
    args: MultiValue,
) -> (Said, Vec<String>) {
    fire_hook_from(resource, (owner, id), args, None)
}

/// [`fire_hook`] for a resource's own event that resource `emitter` emitted: each handler's
/// thread runs for it (`Resource.GetCaller`).
fn fire_hook_from(
    resource: &Resource,
    (owner, id): (&str, &str),
    args: MultiValue,
    emitter: Option<&str>,
) -> (Said, Vec<String>) {
    let mut errors = Vec::new();
    match fire_in(resource, (owner, id), args, emitter, &mut errors) {
        Ok(said) => (said, errors),
        Err(error) => {
            errors.push(crate::failure::with_traceback(owner, id, &error));
            (Said::default(), errors)
        }
    }
}

/// The prefix of a resource's own event's hook id (`'event bank:paid'`, `api/event.lua`).
pub(crate) const EVENT_PREFIX: &str = "event ";

/// What `P.handling` names while a handler runs up to its first wait: its thread, whether
/// `Event.Cancel` may cancel it, and whether it did (`api/event.lua`).
const HANDLING: &str = "handling";

/// How a hook's handlers are run: its flags, and whether `Event.Cancel` works in them (a hook
/// that asks, and a resource's own event).
#[derive(Clone, Copy)]
struct Kind {
    asks: bool,
    single: bool,
    nowait: bool,
    cancellable: bool,
    event: bool,
}

pub(super) fn fire_in(
    resource: &Resource,
    (owner, id): (&str, &str),
    args: MultiValue,
    emitter: Option<&str>,
    errors: &mut Vec<String>,
) -> mlua::Result<Said> {
    let lua = &resource.vm.lua;
    let hooks: Table = lua.named_registry_value(HOOKS)?;
    let Some(spec) = hooks.get::<Option<Table>>(id)? else {
        return Ok(Said::default());
    };
    let flag = |name: &str| {
        spec.get::<Option<bool>>(name)
            .map(Option::unwrap_or_default)
    };
    let event = id.starts_with(EVENT_PREFIX);
    let asks = flag("asks")?;
    let kind = Kind {
        asks,
        single: flag("single")?,
        nowait: flag("nowait")?,
        cancellable: asks || event,
        event,
    };
    let args = match spec.get::<Option<Function>>("from")? {
        Some(from) => {
            let converted: MultiValue = from.call(args)?;
            if converted.is_empty() {
                return Ok(Said::default());
            }
            converted
        }
        None => args,
    };
    let entries = spec
        .get::<Table>("entries")?
        .sequence_values::<Table>()
        .collect::<mlua::Result<Vec<_>>>()?;
    let primitives = primitives(lua)?;
    let mut said = Said::default();
    if !entries.is_empty() {
        resource.vm.counters().event_in();
    }
    for entry in entries {
        if skipped(&entry, kind)? {
            continue;
        }
        let ran = run_entry(resource, (&primitives, &entry), args.clone(), kind, emitter)?;
        said = said.with(answer(resource, (owner, id), &entry, ran, kind, errors)?);
        // A resource's own event that a handler cancelled goes to no handler after it.
        if said.refused && kind.event {
            break;
        }
    }
    Ok(said)
}

/// Whether `entry` is not run: taken off, or a single hook's handler still waiting.
fn skipped(entry: &Table, kind: Kind) -> mlua::Result<bool> {
    if entry.get::<Option<bool>>("removed")?.unwrap_or_default() {
        return Ok(true);
    }
    Ok(kind.single
        && entry
            .get::<Option<Thread>>("thread")?
            .is_some_and(|thread| thread.status() == ThreadStatus::Resumable))
}

/// One handler's run: its thread, what it returned or raised, and whether it cancelled.
struct Ran {
    thread: Thread,
    result: mlua::Result<MultiValue>,
    cancelled: bool,
}

/// What one handler's run answers: refused when it cancelled or a hook that asks was given
/// `false`, agreed when that was given `true`; with a handler that waited kept waiting and an error recorded.
fn answer(
    resource: &Resource,
    (owner, id): (&str, &str),
    entry: &Table,
    ran: Ran,
    kind: Kind,
    errors: &mut Vec<String>,
) -> mlua::Result<Said> {
    let Ran {
        thread,
        result,
        cancelled,
    } = ran;
    match result {
        Err(error) => errors.push(crate::failure::with_traceback(owner, id, &error)),
        Ok(values) if thread.status() == ThreadStatus::Resumable => waited(
            resource,
            (owner, id),
            entry,
            thread,
            &values,
            (kind.asks && !cancelled, kind.single, kind.nowait),
            errors,
        )?,
        Ok(values) => {
            if kind.asks
                && let Some(Value::Boolean(answer)) = values.front()
            {
                return Ok(Said {
                    refused: cancelled || !answer,
                    agreed: *answer && !cancelled,
                });
            }
        }
    }
    Ok(Said {
        refused: cancelled,
        agreed: false,
    })
}

/// Runs one handler on its own thread; a hook that may not wait runs it as if stopping. While
/// it runs up to its first wait, `P.handling` names it, so `Event.Cancel` can cancel it. A
/// handler of a resource's own event runs for the resource that emitted it (`emitter`).
fn run_entry(
    resource: &Resource,
    (primitives, entry): (&Table, &Table),
    args: MultiValue,
    kind: Kind,
    emitter: Option<&str>,
) -> mlua::Result<Ran> {
    let lua = &resource.vm.lua;
    let thread = lua.create_thread(entry.get::<Function>("fn")?)?;
    if let (true, Some(emitter)) = (kind.event, emitter) {
        crate::classes::resource::set_caller(lua, &thread, emitter)?;
    }
    if kind.nowait {
        primitives.set("stopping", true)?;
    } else {
        waitable(lua, &thread)?;
    }
    let handling = lua.create_table()?;
    handling.set("thread", thread.clone())?;
    handling.set("cancellable", kind.cancellable)?;
    handling.set("asks", kind.asks)?;
    let outer: Value = primitives.get(HANDLING)?;
    primitives.set(HANDLING, handling.clone())?;
    let result = resource.vm.resume(&thread, args);
    primitives.set(HANDLING, outer)?;
    if kind.nowait {
        primitives.set("stopping", false)?;
    }
    let cancelled = handling
        .get::<Option<bool>>("cancelled")?
        .unwrap_or_default();
    Ok(Ran {
        thread,
        result,
        cancelled,
    })
}

/// A handler that waited: kept waiting (and, for a single hook, kept as its entry's thread);
/// a hook that may not wait or that asks says so.
fn waited(
    resource: &Resource,
    (owner, id): (&str, &str),
    entry: &Table,
    thread: Thread,
    values: &MultiValue,
    (asks, single, nowait): (bool, bool, bool),
    errors: &mut Vec<String>,
) -> mlua::Result<()> {
    if nowait {
        errors.push(format!("{owner}/{id}: its handlers cannot wait"));
        return Ok(());
    }
    if single {
        entry.set("thread", thread.clone())?;
    }
    if let Err(error) = keep_waiting(&resource.state, thread, values) {
        errors.push(crate::failure::in_handler(owner, id, &error));
    } else if asks {
        let mut state = lock(&resource.state)?;
        if state.outgoing.len() < crate::runtime::RESOURCE_QUEUE {
            state.outgoing.push_back(Outbound::Debug {
                resource: owner.to_owned(),
                message: format!("{id}: a handler waited before it answered, so it allowed"),
            });
        }
    }
    Ok(())
}

impl Runtime {
    /// Whether any running resource has a handler for hook `id`: a hook nobody listens to need
    /// not be fired, nor its arguments made.
    pub fn listens_to(&self, id: &str) -> bool {
        self.resources.values().any(|resource| {
            resource
                .state
                .lock()
                .is_ok_and(|state| state.listening.contains_key(id))
        })
    }

    /// Fire hook `id` (`'Player.OnDied'`; a hook that takes a key before its handler,
    /// `'Nui.OnCallback <key>'`) with these arguments: in every resource that listens, in the
    /// order they started, the hook's `from` turns them into the handlers' arguments, and each
    /// handler runs as a thread. Whether it is allowed: false when a handler of a hook that asks
    /// returned false or called `Event.Cancel`. A resource's own event that a handler cancelled
    /// goes to no handler after it.
    pub fn fire(&mut self, id: &str, args: &[serde_json::Value]) -> bool {
        !self.ask(id, args).refused
    }

    /// [`Runtime::fire`], and what the handlers said: for a hook where silence is no yes.
    pub fn ask(&mut self, id: &str, args: &[serde_json::Value]) -> Said {
        self.ask_with(id, None, |_, lua| {
            args.iter()
                .map(|arg| crate::to_lua(lua, arg))
                .collect::<mlua::Result<MultiValue>>()
        })
    }

    /// Run hook `id` in one resource only, its errors named `what` in the log.
    pub fn fire_in(
        &mut self,
        resource: &str,
        (id, what): (&str, &str),
        args: &[serde_json::Value],
    ) {
        let (_, errors) = self.ask_in(resource, (id, what), args);
        for error in errors {
            self.record(error);
        }
    }

    /// Ask one resource a question by hook `id`: whether its handler returned true, or none when
    /// it failed, ran too long, or the resource has no handler. `what` names it in the log;
    /// `quiet`: the log was told of its errors before.
    pub fn question(
        &mut self,
        resource: &str,
        (id, what): (&str, &str),
        args: &[serde_json::Value],
        quiet: bool,
    ) -> Option<bool> {
        let (said, errors) = self.ask_in(resource, (id, what), args);
        let failed = said.is_none() || !errors.is_empty();
        if !quiet {
            for error in errors {
                self.record(error);
            }
        }
        said.filter(|_| !failed).map(|said| said.agreed)
    }

    fn ask_in(
        &self,
        name: &str,
        (id, what): (&str, &str),
        args: &[serde_json::Value],
    ) -> (Option<Said>, Vec<String>) {
        let Some(resource) = self.resources.get(name) else {
            return (None, Vec::new());
        };
        let lua = &resource.vm.lua;
        let args = args.iter().map(|arg| crate::to_lua(lua, arg));
        let (said, errors) = match args.collect::<mlua::Result<MultiValue>>() {
            Ok(args) => {
                let (said, errors) = fire_hook(resource, name, id, args);
                (Some(said), errors)
            }
            Err(error) => (None, vec![crate::failure::with_traceback(name, id, &error)]),
        };
        let named = |error: String| error.replacen(id, what, 1);
        (said, errors.into_iter().map(named).collect())
    }

    /// [`Runtime::fire`] with arguments made for each resource.
    pub(crate) fn fire_with(
        &mut self,
        id: &str,
        args: impl FnMut(&str, &Lua) -> mlua::Result<MultiValue>,
    ) -> bool {
        !self.ask_with(id, None, args).refused
    }

    /// What the handlers of hook `id` said; `emitter` is the resource that emitted it, for a
    /// resource's own event.
    fn ask_with(
        &mut self,
        id: &str,
        emitter: Option<&str>,
        mut args: impl FnMut(&str, &Lua) -> mlua::Result<MultiValue>,
    ) -> Said {
        let mut all = Said::default();
        let mut errors = Vec::new();
        for name in &self.order {
            let Some(resource) = self.resources.get(name) else {
                continue;
            };
            let listening = resource
                .state
                .lock()
                .is_ok_and(|state| state.listening.contains_key(id));
            if !listening {
                continue;
            }
            match args(name, &resource.vm.lua) {
                Ok(values) => {
                    let (said, mut failed) = fire_hook_from(resource, (name, id), values, emitter);
                    all = all.with(said);
                    errors.append(&mut failed);
                    // A cancelled event reaches no resource after this one.
                    if said.refused && id.starts_with(EVENT_PREFIX) {
                        break;
                    }
                }
                Err(error) => errors.push(crate::failure::with_traceback(name, id, &error)),
            }
        }
        for error in errors {
            self.record(error);
        }
        all
    }

    /// Hand the events emitted since the last tick to the resources that hear them.
    pub(super) fn deliver_events(&mut self) {
        let mut queued = Vec::new();
        for name in &self.order {
            if let Some(resource) = self.resources.get(name)
                && let Ok(mut state) = resource.state.lock()
            {
                resource.vm.counters().events_out(state.emitted.len());
                for (event, args) in state.emitted.drain(..) {
                    queued.push((name.clone(), resource.vm.lua.clone(), event, args));
                }
            }
        }
        for (origin, origin_lua, event, args) in queued {
            let alive = self.exports.alive(&origin);
            self.ask_with(&format!("event {event}"), Some(&origin), |target, lua| {
                let n: usize = args.get("n")?;
                let values = (1..=n)
                    .map(|index| args.raw_get::<Value>(index))
                    .collect::<mlua::Result<MultiValue>>()?;
                if target == origin {
                    return Ok(values);
                }
                let alive = alive
                    .clone()
                    .ok_or_else(|| mlua::Error::runtime("the event's resource stopped"))?;
                Transfer {
                    origin: &origin_lua,
                    target: lua,
                    alive,
                    names: (&origin, target),
                }
                .values(values)
            });
        }
    }

    /// `Resource.OnStarted` for resource `name`.
    pub(crate) fn started(&mut self, name: &str) {
        self.fire_with("Resource.OnStarted", |_, lua| {
            Ok(MultiValue::from_vec(vec![Value::String(
                lua.create_string(name)?,
            )]))
        });
    }

    /// `Resource.OnStopping` for resource `name`.
    pub(crate) fn stopping(&mut self, name: &str) {
        self.fire_with("Resource.OnStopping", |_, lua| {
            Ok(MultiValue::from_vec(vec![Value::String(
                lua.create_string(name)?,
            )]))
        });
    }
}
