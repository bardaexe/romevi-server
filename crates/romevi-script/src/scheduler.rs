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
            ("manifest.lua".into(), b"server_script 'main.lua'".to_vec()),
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
    fn promises_resolve_reject_and_chain_as_on_fivem() {
        let mut runtime = started(
            r#"
            local seen = {}
            local p = promise.new()
            assert(p.state == 0 and p.value == nil)
            p:next(function(v) seen[#seen + 1] = 'first ' .. v return v * 2 end)
             :next(function(v) seen[#seen + 1] = 'second ' .. v error('stop', 0) end)
             :next(function() seen[#seen + 1] = 'skipped' end)
             :next(nil, function(err) seen[#seen + 1] = 'caught ' .. err return 'recovered' end)
             :next(function(v) seen[#seen + 1] = v end)
            assert(#seen == 0, 'callbacks wait for the promise')
            assert(p:resolve(21) == p)
            p:resolve(99)
            p:reject('late')
            assert(p.state == 3 and p.value == 21, 'a promise settles once')
            assert(table.concat(seen, ',') == 'first 21,second 42,caught stop,recovered', table.concat(seen, ','))

            -- Already settled: next runs at once; no handler passes the outcome on.
            local failed = promise.new():reject('bad')
            assert(failed.state == 4 and failed.value == 'bad')
            local passed
            failed:next(function() end):next(nil, function(err) passed = err end)
            assert(passed == 'bad')

            -- Resolving with a promise follows it; with itself is an error.
            local outer, inner = promise.new(), promise.new()
            outer:resolve(inner)
            assert(outer.state == 0)
            outer:reject('ignored: outer is following inner')
            inner:resolve('inner value')
            assert(outer.state == 3 and outer.value == 'inner value')
            local self = promise.new()
            self:resolve(self)
            assert(self.state == 4)

            -- The executor form; an error in it rejects.
            assert(promise.new(function(q) q:resolve(5) end).value == 5)
            assert(promise.new(function() error('nope', 0) end).value == 'nope')

            -- all, first, map.
            local a, b = promise.new(), promise.new()
            local all = promise.all({ a, b, 3 })
            b:resolve('b')
            assert(all.state == 0)
            a:resolve('a')
            assert(all.state == 3 and table.concat(all.value, ',') == 'a,b,3')
            assert(promise.all({}).state == 3 and #promise.all({}).value == 0)
            local c, d = promise.new(), promise.new()
            local some = promise.all({ c, d })
            c:reject('c failed')
            assert(some.state == 0, 'all waits for every promise')
            d:resolve('d')
            assert(some.state == 4 and some.value[1] == 'c failed' and some.value[2] == 'd')
            local e, f = promise.new(), promise.new()
            local first = promise.first({ e, f })
            f:resolve('f')
            e:resolve('e')
            assert(first.value == 'f')
            local order = {}
            local mapped = promise.map({ 1, 2, 3 }, function(n) order[#order + 1] = n return n * 10 end)
            assert(mapped.state == 3 and table.concat(mapped.value, ',') == '10,20,30')
            local many = {}
            for i = 1, 500 do many[i] = i end
            assert(#promise.map(many, function(n) return promise.new():resolve(n) end).value == 500)
            assert(promise.map({ 1, 2 }, function(n) if n == 2 then error('two', 0) end return n end).value == 'two')
            print('ok')
            "#,
        );
        assert_eq!(printed(&mut runtime), ["ok"]);
    }

    #[test]
    fn a_thread_awaits_a_promise_and_nothing_else_may() {
        let mut runtime = started(
            r#"
            local later, failing = promise.new(), promise.new()
            CreateThread(function()
                print('got ' .. Citizen.Await(later))
                local ok, err = pcall(Citizen.Await, failing)
                print(('failed %s %s'):format(tostring(ok), err))
                print('settled ' .. Citizen.Await(promise.new():resolve('now')))
            end)
            SetTimeout(100, function() later:resolve('later') end)
            SetTimeout(200, function() failing:reject('broken') end)

            local ok, err = pcall(Citizen.Await, promise.new():resolve(1))
            print(('top %s %s'):format(tostring(ok), err))
            AddEventHandler('ask', function()
                local ok, err = pcall(Citizen.Await, promise.new())
                print(('handler %s %s'):format(tostring(ok), err))
            end)
            print(select(2, pcall(Citizen.Await, 5)))
            "#,
        );
        let start = printed(&mut runtime);
        assert_eq!(start.len(), 2, "{start:?}");
        assert!(
            start[0].starts_with("top false")
                && start[0]
                    .contains("Citizen.Await waits for the promise, so it runs only in a thread"),
            "{start:?}"
        );
        assert!(start[1].contains("a promise is required"), "{start:?}");
        runtime.dispatch(
            &romevi_session::resource::Event::new("ask", vec![]).unwrap(),
            None,
        );
        let handler = printed(&mut runtime);
        assert!(
            handler[0].starts_with("handler false") && handler[0].contains("only in a thread"),
            "{handler:?}"
        );
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        assert!(printed(&mut runtime).is_empty(), "the thread waits");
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
