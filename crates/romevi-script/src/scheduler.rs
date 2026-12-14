use crate::runtime::Resource;
use mlua::{Function, MultiValue, Thread, ThreadStatus, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) struct Task {
    pub thread: Thread,
    pub due: Duration,
}

/// The scheduler's threads (`CreateThread`, `SetTimeout`), as keys of a table with weak keys:
/// only they may wait for a promise (`Citizen.Await`).
pub(crate) const THREADS: &str = "romevi.threads";
/// A function that says whether the running code is one of those threads.
pub(crate) const WAITABLE: &str = "romevi.waitable";

pub(crate) fn install(resource: &Resource) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let threads = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.set("__mode", "k")?;
    threads.set_metatable(Some(weak))?;
    lua.set_named_registry_value(THREADS, &threads)?;
    for name in ["CreateThread", "SetTimeout"] {
        let state = Arc::clone(&resource.state);
        let threads = threads.clone();
        lua.globals().set(
            name,
            lua.create_function(move |lua, mut args: MultiValue| {
                let delay = if name == "SetTimeout" {
                    match args.pop_front() {
                        Some(Value::Integer(ms)) => {
                            u64::try_from(ms).map_err(mlua::Error::external)?
                        }
                        _ => return Err(mlua::Error::runtime("timeout milliseconds required")),
                    }
                } else {
                    0
                };
                let function = match args.pop_front() {
                    Some(Value::Function(f)) => f,
                    _ => return Err(mlua::Error::runtime("thread function required")),
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.tasks.len() >= 128 {
                    return Err(mlua::Error::runtime("thread limit"));
                }
                let due = state.now.saturating_add(Duration::from_millis(delay));
                let thread = lua.create_thread(function)?;
                threads.raw_set(&thread, true)?;
                state.tasks.push(Task { thread, due });
                Ok(())
            })?,
        )?;
    }
    let wait: Function = lua
        .load("return function(ms) return coroutine.yield(ms or 0) end")
        .eval()?;
    lua.globals().set("Wait", wait.clone())?;
    let citizen: mlua::Table = lua.globals().get("Citizen")?;
    citizen.set("Wait", wait)?;
    citizen.set(
        "CreateThread",
        lua.globals().get::<Function>("CreateThread")?,
    )?;
    // The rest of FiveM's `Citizen` table, made of the above.
    lua.load(
        r#"
        SetTimeout = SetTimeout or function(ms, callback)
            CreateThread(function() Wait(ms) callback() end)
        end
        Citizen.SetTimeout = SetTimeout
        Citizen.Trace = function(text) print((tostring(text):gsub('\n$', ''))) end
        "#,
    )
    .set_name("=citizen")
    .exec()?;
    // `promise` and `Citizen.Await`.
    let waitable = lua
        .load(include_str!("promise.lua"))
        .set_name("=promise")
        .call::<Function>(threads)?;
    lua.set_named_registry_value(WAITABLE, waitable)
}

pub(crate) fn tick(resource: &Resource, clock: (Duration, Instant)) -> Vec<mlua::Error> {
    let tasks = match resource.state.lock() {
        Ok(mut state) => {
            state.now = clock.0;
            std::mem::take(&mut state.tasks)
        }
        Err(error) => return vec![mlua::Error::runtime(error.to_string())],
    };
    let mut pending = Vec::new();
    let mut resumed = Vec::new();
    let mut errors = Vec::new();
    for mut task in tasks {
        if task.due > clock.0 || Instant::now() >= clock.1 {
            pending.push(task);
            continue;
        }
        match resource.vm.resume(&task.thread, MultiValue::new()) {
            Ok(values) if task.thread.status() == ThreadStatus::Resumable => {
                let delay = match values.front() {
                    Some(Value::Integer(ms)) => u64::try_from(*ms).ok(),
                    None | Some(Value::Nil) => Some(0),
                    _ => None,
                };
                match delay {
                    Some(delay) => {
                        task.due = clock.0.saturating_add(Duration::from_millis(delay));
                        resumed.push(task);
                    }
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
            pending.append(&mut resumed);
            pending.append(&mut state.tasks);
            if pending.len() > 128 {
                pending.truncate(128);
                errors.push(mlua::Error::runtime("thread limit"));
            }
            state.tasks = pending;
        }
        Err(error) => errors.push(mlua::Error::runtime(error.to_string())),
    }
    errors
}

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime, Side};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use std::{collections::BTreeMap, time::Duration};

    fn started(script: &str) -> Runtime {
        let files = BTreeMap::from([
            ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
            ("main.lua".into(), script.as_bytes().to_vec()),
        ]);
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &CachedResource {
                    info: ResourceInfo {
                        name: "promises".into(),
                        version_hash: version_hash(&files),
                    },
                    files,
                },
                None,
            )
            .unwrap();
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
            assert(self:GetState() == 'rejected')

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
