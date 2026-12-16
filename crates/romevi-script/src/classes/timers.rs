// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Timers (`Timer.After`, `Timer.Every`): the ones due run at each tick.

use super::*;
use crate::runtime::{Resource, Runtime};
use mlua::{Function, MultiValue, Thread, ThreadStatus, Value};
use std::time::Duration;

/// A timer of `Timer.After` or `Timer.Every`.
pub(crate) struct TimerEntry {
    pub(super) id: u64,
    pub(super) due: Duration,
    pub(super) every: Option<Duration>,
    pub(super) function: Function,
    /// Its last call, while that may still be waiting (Every).
    pub(super) thread: Option<Thread>,
}

/// Run the timers of one resource that are due; the errors to log.
pub(crate) fn tick_timers(resource: &Resource, owner: &str) -> Vec<String> {
    let due = {
        let Ok(mut state) = resource.state.lock() else {
            return Vec::new();
        };
        let now = state.now;
        let mut due = Vec::new();
        state.timers.retain_mut(|timer| {
            if timer.due > now {
                return true;
            }
            let Some(every) = timer.every else {
                due.push((timer.id, timer.function.clone(), false));
                return false;
            };
            let busy = timer
                .thread
                .as_ref()
                .is_some_and(|thread| thread.status() == ThreadStatus::Resumable);
            if !busy {
                due.push((timer.id, timer.function.clone(), true));
            }
            timer.due = timer.due.saturating_add(every);
            if timer.due <= now {
                timer.due = now.saturating_add(every);
            }
            true
        });
        due
    };
    let lua = &resource.vm.lua;
    let mut errors = Vec::new();
    for (id, function, every) in due {
        let result = (|| {
            let thread = lua.create_thread(function)?;
            waitable(lua, &thread)?;
            let values = resource.vm.resume(&thread, MultiValue::new())?;
            if thread.status() == ThreadStatus::Resumable {
                if every
                    && let Ok(mut state) = resource.state.lock()
                    && let Some(timer) = state.timers.iter_mut().find(|timer| timer.id == id)
                {
                    timer.thread = Some(thread.clone());
                }
                keep_waiting(&resource.state, thread, &values)?;
            }
            Ok::<(), mlua::Error>(())
        })();
        if let Err(error) = result {
            errors.push(crate::failure::with_traceback(owner, "Timer", &error));
        }
    }
    errors
}

impl Runtime {
    /// Before a tick's threads: the clock, the events emitted since the last tick, and
    /// `Server.OnTick`.
    pub(crate) fn before_tick(&mut self, now: Duration) {
        self.now = now;
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                state.now = now;
            }
        }
        self.deliver_events();
        let since = self.last_tick.map_or(now, |last| now.saturating_sub(last));
        if self.last_tick.is_none() || since >= TICK {
            self.last_tick = Some(now);
            if self.listens_to("Server.OnTick") {
                let ms = i64::try_from(since.as_millis()).unwrap_or(i64::MAX);
                self.fire_with("Server.OnTick", |_, _| {
                    Ok(MultiValue::from_vec(vec![Value::Integer(ms)]))
                });
            }
        }
    }
}
