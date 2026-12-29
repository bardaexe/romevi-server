// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Threads that wait (`Thread.Wait`, a handler or a timer that waits, a top level that waits):
//! each goes on once the runtime's clock reaches the time it asked for.
//!
//! A thread that awaits a promise, a task or a native's answer parks instead (`api.Park`): its
//! `due` is [`PARKED`], so no tick resumes it, until what it waits for settles and wakes it
//! ([`wake`]). Woken outside the threads' turn (a game's answer, a timer, an event), it goes on
//! in that tick's or the next tick's turn; woken by another thread while the threads run, in the
//! next tick's.
//!
//! An export's callee runs in its caller's thread (`classes/exports.rs`): when it parks, its
//! caller reads that as a wait for the next tick and asks again each tick until it is done.
use crate::{
    classes::{PARKED, THREADS, due_after},
    runtime::{Resource, State},
};
use mlua::{MultiValue, Thread, ThreadStatus};
use std::time::{Duration, Instant};

/// The most threads a resource keeps as woken while a tick has its tasks out: a thread is
/// kept once, and past this every parked thread wakes as the tick ends (a wake for nothing
/// only parks it again).
pub(crate) const WOKEN: usize = THREADS;

/// A resource's thread, waiting until the runtime's clock reaches `due`.
pub(crate) struct Task {
    pub thread: Thread,
    pub due: Duration,
}

/// Wake `thread` if it is parked: at once when it is one of the resource's tasks, else (a
/// tick has the tasks out) as the tick ends. A thread that is not parked stays as it is.
pub(crate) fn wake(state: &mut State, thread: Thread) {
    let now = state.now;
    if let Some(task) = state.tasks.iter_mut().find(|task| task.thread == thread) {
        if task.due == PARKED {
            task.due = now;
        }
        return;
    }
    if state.woken.contains(&thread) {
        return;
    }
    if state.woken.len() < WOKEN {
        state.woken.push(thread);
    } else {
        state.woken_all = true;
    }
}

/// Resume the threads of `resource` that are due, once each, while the wall clock is before
/// the deadline. `clock` is the runtime's time and that deadline. The errors of threads that
/// failed, in order.
pub(crate) fn tick(resource: &Resource, (now, deadline): (Duration, Instant)) -> Vec<mlua::Error> {
    let poisoned = |error: String| vec![mlua::Error::runtime(error)];
    // Taken out: the threads run without the lock, and may add threads or output themselves.
    let tasks = match resource.state.lock() {
        Ok(mut state) => {
            state.now = now;
            // Most ticks have nothing due: the list stays where it is.
            if state.tasks.iter().all(|task| task.due > now) {
                return Vec::new();
            }
            std::mem::take(&mut state.tasks)
        }
        Err(error) => return poisoned(error.to_string()),
    };
    let mut errors = Vec::new();
    let mut left = Vec::new();
    let mut again = Vec::new();
    for task in tasks {
        if task.due > now || Instant::now() >= deadline {
            left.push(task);
            continue;
        }
        match resource.vm.resume(&task.thread, MultiValue::new()) {
            Ok(values) if task.thread.status() == ThreadStatus::Resumable => {
                match due_after(&values, now) {
                    Some(due) => again.push(Task {
                        thread: task.thread,
                        due,
                    }),
                    None => errors.push(mlua::Error::runtime(
                        "Wait requires nonnegative integer milliseconds",
                    )),
                }
            }
            Ok(_) => {}
            Err(error) => errors.push(error),
        }
    }
    match resource.state.lock() {
        Ok(mut state) => {
            left.append(&mut again);
            errors.extend(merge(&mut state, left, now));
        }
        Err(error) => errors.extend(poisoned(error.to_string())),
    }
    errors
}

/// Put the tick's tasks back (those it left out first, then those it ran), before those made
/// while it ran, waking the parked ones woken meanwhile. The error when they are more than a resource may have.
fn merge(state: &mut State, mut tasks: Vec<Task>, now: Duration) -> Option<mlua::Error> {
    tasks.append(&mut state.tasks);
    let woken = std::mem::take(&mut state.woken);
    let all = std::mem::take(&mut state.woken_all);
    for task in &mut tasks {
        if task.due == PARKED && (all || woken.contains(&task.thread)) {
            task.due = now;
        }
    }
    let over = tasks.len() > THREADS;
    tasks.truncate(THREADS);
    state.tasks = tasks;
    over.then(|| mlua::Error::runtime("thread limit"))
}

#[cfg(test)]
#[path = "scheduler_tests.rs"]
mod parked_tests;

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use std::{collections::BTreeMap, time::Duration};

    fn started(script: &str) -> Runtime {
        let files = BTreeMap::from([
            (
                "manifest.toml".to_owned(),
                b"scripts = ['main.lua']".to_vec(),
            ),
            ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ]);
        let bundle = CachedResource {
            info: ResourceInfo {
                name: "promises".into(),
                version_hash: version_hash(&files),
            },
            files,
        };
        let mut runtime = Runtime::new();
        runtime.start(&bundle).unwrap();
        runtime
    }

    fn printed(runtime: &mut Runtime) -> Vec<String> {
        runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::Log { message, .. } => Some(message),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn promises_resolve_reject_and_chain() {
        let mut runtime = started(
            r#"
            local seen = {}
            -- What a settled promise holds, read at once.
            local function value(p)
                local held
                p:Then(function(v) held = v end, function(why) held = why end)
                return held
            end
            local p = Promise.New()
            assert(p:GetState() == 'pending' and value(p) == nil)
            p:Then(function(v) seen[#seen + 1] = 'first ' .. v return v * 2 end)
             :Then(function(v) seen[#seen + 1] = 'second ' .. v error('stop', 0) end)
             :Then(function() seen[#seen + 1] = 'skipped' end)
             :Then(nil, function(err) seen[#seen + 1] = 'caught ' .. err return 'recovered' end)
             :Then(function(v) seen[#seen + 1] = v end)
            assert(#seen == 0, 'callbacks wait for the promise')
            p:Resolve(21)
            p:Resolve(99)
            p:Reject('late')
            assert(p:GetState() == 'resolved' and value(p) == 21, 'a promise settles once')
            assert(table.concat(seen, ',') == 'first 21,second 42,caught stop,recovered', table.concat(seen, ','))

            -- Already settled: Then runs at once; no handler passes the outcome on.
            local failed = Promise.New()
            failed:Reject('bad')
            assert(failed:GetState() == 'rejected' and value(failed) == 'bad')
            local passed
            failed:Then(function() end):Then(nil, function(err) passed = err end)
            assert(passed == 'bad')

            -- Resolving with a promise follows it; with itself is an error.
            local outer, inner = Promise.New(), Promise.New()
            outer:Resolve(inner)
            assert(outer:GetState() == 'pending')
            outer:Reject('ignored: outer is following inner')
            inner:Resolve('inner value')
            assert(outer:GetState() == 'resolved' and value(outer) == 'inner value')
            local self = Promise.New()
            self:Resolve(self)
            assert(self:GetState() == 'rejected' and value(self) == 'a promise cannot be resolved with itself')

            -- The executor form; an error in it rejects.
            assert(value(Promise.New(function(resolve) resolve(5) end)) == 5)
            assert(value(Promise.New(function() error('nope', 0) end)) == 'nope')

            -- All, First, Map.
            local a, b = Promise.New(), Promise.New()
            local all = Promise.All({ a, b, 3 })
            b:Resolve('b')
            assert(all:GetState() == 'pending')
            a:Resolve('a')
            assert(all:GetState() == 'resolved' and table.concat(value(all), ',') == 'a,b,3')
            assert(Promise.All({}):GetState() == 'resolved' and #value(Promise.All({})) == 0)
            -- All rejects with the first failure, without waiting for the rest.
            local c, d = Promise.New(), Promise.New()
            local some = Promise.All({ c, d })
            c:Reject('c failed')
            assert(some:GetState() == 'rejected' and value(some) == 'c failed')
            d:Resolve('d')
            assert(value(some) == 'c failed')
            local e, f = Promise.New(), Promise.New()
            local first = Promise.First({ e, f })
            f:Resolve('f')
            e:Resolve('e')
            assert(value(first) == 'f')
            local mapped = Promise.Map({ 1, 2, 3 }, function(n) return n * 10 end)
            assert(mapped:GetState() == 'resolved' and table.concat(value(mapped), ',') == '10,20,30')
            assert(value(Promise.Map({ 1, 2 }, function(n) if n == 2 then error('two', 0) end return n end)) == 'two')
            -- Many at once: made a hundred a tick, within the instruction budget, then mapped.
            Thread.Create(function()
                local many = {}
                for i = 1, 500 do
                    many[i] = Promise.New()
                    many[i]:Resolve(i)
                    if i % 100 == 0 then Thread.Wait(0) end
                end
                assert(#value(Promise.Map(many, function(q) return q end)) == 500)
                print('ok')
            end)
            "#,
        );
        for ms in 0..6 {
            runtime.tick(Duration::from_millis(ms), Duration::from_millis(50));
        }
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        assert_eq!(printed(&mut runtime), ["ok"]);
    }

    #[test]
    fn a_thread_awaits_a_promise_and_so_may_the_top_level_and_a_handler() {
        let mut runtime = started(
            r#"
            local later, failing = Promise.New(), Promise.New()
            Thread.Create(function()
                print('got ' .. later:Await())
                local ok, err = pcall(failing.Await, failing)
                print(('failed %s %s'):format(tostring(ok), err))
                local now = Promise.New()
                now:Resolve('now')
                print('settled ' .. now:Await())
            end)
            Timer.After(100, function() later:Resolve('later') end)
            Timer.After(200, function() failing:Reject('broken') end)

            local ready = Promise.New()
            ready:Resolve(1)
            print('top ' .. ready:Await())
            Event.On('ask', function()
                local asked = Promise.New()
                Timer.After(0, function() asked:Resolve('answered') end)
                print('handler ' .. asked:Await())
            end)
            print(select(2, pcall(function() return Promise.Await(5) end)))
            "#,
        );
        let start = printed(&mut runtime);
        assert_eq!(start.len(), 2, "{start:?}");
        assert_eq!(start[0], "top 1");
        assert!(start[1].contains("promise:Await"), "{start:?}");
        assert!(runtime.fire("event ask", &[]));
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
        assert_eq!(
            printed(&mut runtime),
            ["handler answered"],
            "the handler waits"
        );
        runtime.tick(Duration::from_millis(100), Duration::from_millis(50));
        runtime.tick(Duration::from_millis(110), Duration::from_millis(50));
        assert_eq!(printed(&mut runtime), ["got later"]);
        runtime.tick(Duration::from_millis(200), Duration::from_millis(50));
        runtime.tick(Duration::from_millis(210), Duration::from_millis(50));
        let rest = printed(&mut runtime);
        assert_eq!(rest.len(), 2, "{rest:?}");
        assert!(
            rest[0].starts_with("failed false") && rest[0].ends_with("broken"),
            "{rest:?}"
        );
        assert_eq!(rest[1], "settled now");
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }
}
