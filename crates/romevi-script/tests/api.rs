// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The scripting API's core (docs/design/SCRIPT-API.md, phase 2), as resources use it: real
//! resources started in a runtime, ticked by hand.
use romevi_script::{Outbound, Runtime};
use romevi_session::resource::{self, cache::CachedResource};
use std::{collections::BTreeMap, time::Duration};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.toml".into(), b"scripts = ['main.lua']".to_vec()),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ("data/hello.txt".to_owned(), b"hello".to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn started(scripts: &[(&str, &str)]) -> Runtime {
    let mut runtime = Runtime::new();
    for (name, script) in scripts {
        runtime.start(&bundle(name, script)).unwrap();
    }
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

fn tick(runtime: &mut Runtime, ms: u64) {
    runtime.tick(Duration::from_millis(ms), Duration::from_millis(100));
}

fn clean(runtime: &Runtime) {
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}

#[test]
fn hook_handlers_run_as_threads_and_may_wait() {
    let mut runtime = started(&[(
        "ticker",
        r#"
        Server.OnTick(function(ms)
            print('tick ' .. ms)
            Thread.Wait(50)
            print('woke')
        end)
        Event.On('ticker:ping', function(word)
            print('heard ' .. word)
            local later = Promise.New()
            Timer.After(30, function() later:Resolve('pong') end)
            print('got ' .. later:Await())
        end)
        Resource.OnStarted(function(name) print('started ' .. name) end)
        "#,
    )]);
    // A resource hears its own start.
    assert_eq!(printed(&mut runtime), ["started ticker"]);
    tick(&mut runtime, 0);
    assert_eq!(printed(&mut runtime), ["tick 0"]);
    // Still waiting: not started again.
    tick(&mut runtime, 20);
    assert!(printed(&mut runtime).is_empty());
    tick(&mut runtime, 60);
    assert_eq!(printed(&mut runtime), ["woke"]);
    tick(&mut runtime, 80);
    assert_eq!(printed(&mut runtime), ["tick 20"]);

    // An event emitted by another resource, heard at the next tick; its handler awaits.
    runtime
        .start(&bundle("caller", "Event.Emit('ticker:ping', 'hi')"))
        .unwrap();
    assert_eq!(printed(&mut runtime), ["started caller"]);
    tick(&mut runtime, 200);
    let heard = printed(&mut runtime);
    assert!(heard.contains(&"heard hi".to_owned()), "{heard:?}");
    tick(&mut runtime, 240);
    tick(&mut runtime, 250);
    assert!(printed(&mut runtime).contains(&"got pong".to_owned()));
    clean(&runtime);
}

#[test]
fn the_top_level_may_wait_while_the_resource_loads() {
    let mut runtime = started(&[(
        "loader",
        r#"
        print('before')
        Thread.Wait(100)
        print('after')
        "#,
    )]);
    assert_eq!(printed(&mut runtime), ["before"]);
    tick(&mut runtime, 100);
    assert_eq!(printed(&mut runtime), ["after"]);
    // A bare yield is not a wait.
    let error = Runtime::new()
        .start(&bundle("yield", "coroutine.yield(10)"))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("only Thread.Wait and promise:Await"),
        "{error}"
    );
    clean(&runtime);
}

#[test]
fn timers_call_after_a_delay_or_every_so_often() {
    let mut runtime = started(&[(
        "timers",
        r#"
        calls, slow = 0, 0
        every = Timer.Every(100, function() calls = calls + 1 end)
        local waiting = Timer.Every(100, function()
            slow = slow + 1
            Thread.Wait(250)
        end)
        once = Timer.After(50, function() print('once at ' .. Timer.Now()) end)
        Event.On('timers:check', function()
            print(('calls %d slow %d once %s every %s'):format(calls, slow, tostring(once:IsActive()), tostring(every:IsActive())))
        end)
        Event.On('timers:cancel', function()
            print(('cancel %s %s'):format(tostring(every:Cancel()), tostring(every:Cancel())))
        end)
        "#,
    )]);
    for ms in (0..=500).step_by(10) {
        tick(&mut runtime, ms);
    }
    let log = printed(&mut runtime);
    assert_eq!(log, ["once at 50"]);
    runtime.fire("event timers:check", &[]);
    // Every 100 ms from 100 to 500: five calls. The slow one runs at 100, waits until 350, then
    // its next call is at 400.
    assert_eq!(
        printed(&mut runtime),
        ["calls 5 slow 2 once false every true"]
    );
    runtime.fire("event timers:cancel", &[]);
    assert_eq!(printed(&mut runtime), ["cancel true false"]);
    for ms in (510..=800).step_by(10) {
        tick(&mut runtime, ms);
    }
    // The slow one's call at 400 waits until 650, so 500 and 600 are skipped; 700 calls; 800 is
    // skipped again.
    runtime.fire("event timers:check", &[]);
    assert_eq!(
        printed(&mut runtime),
        ["calls 5 slow 3 once false every false"]
    );
    clean(&runtime);
}

#[test]
fn promises_settle_once_and_combine() {
    let mut runtime = started(&[(
        "promises",
        r#"
        local seen = {}
        local function log(text) seen[#seen + 1] = text end

        local a, b = Promise.New(), Promise.New()
        local all = Promise.All({ a, b, 3 })
        b:Resolve('b')
        assert(all:GetState() == 'pending')
        a:Resolve('a', 'ignored second value')
        a:Resolve('late')
        assert(all:GetState() == 'resolved')
        all:Then(function(list) log('all ' .. table.concat(list, ',')) end)

        local c, d = Promise.New(), Promise.New()
        Promise.All({ c, d }):Then(nil, function(reason) log('all failed ' .. reason) end)
        d:Reject('d failed')
        c:Reject('c failed')

        local e, f = Promise.New(), Promise.New()
        Promise.First({ e, f }):Then(function(value) log('first ' .. value) end)
        f:Resolve('f')
        e:Resolve('e')

        Promise.Map({ 1, 2, 3 }, function(n) return n * 10 end)
            :Then(function(list) log('map ' .. table.concat(list, ',')) end)
        Promise.Map({ 1, 2 }, function(n) if n == 2 then error('two', 0) end return n end)
            :Then(nil, function(reason) log('map failed ' .. reason) end)

        Promise.New(function(resolve) resolve(5, 6) end)
            :Then(function(x, y) return x + y end)
            :Then(function(sum) log('chained ' .. sum) end)
        Promise.New(function() error('nope', 0) end):Then(nil, function(why) log('executor ' .. why) end)

        local outer, inner = Promise.New(), Promise.New()
        outer:Resolve(inner)
        inner:Resolve('followed')
        log('outer ' .. outer:GetState() .. ' ' .. tostring(outer:Await()))

        print(table.concat(seen, '; '))

        local later = Promise.New()
        Thread.Create(function()
            print('awaited ' .. later:Await())
            local ok, why = pcall(function() return Promise.New(function(_, reject) reject('broken') end):Await() end)
            print('raised ' .. tostring(ok) .. ' ' .. why)
        end)
        Timer.After(100, function() later:Resolve('later') end)
        "#,
    )]);
    assert_eq!(
        printed(&mut runtime),
        [
            "all a,b,3; all failed d failed; first f; map 10,20,30; map failed two; chained 11; executor nope; outer resolved followed"
        ]
    );
    for ms in (0..=120).step_by(10) {
        tick(&mut runtime, ms);
    }
    assert_eq!(
        printed(&mut runtime),
        ["awaited later", "raised false broken"]
    );
    clean(&runtime);
}

#[test]
fn a_thousand_promises_fit_in_one_resume() {
    // Made and resolved at the top level, and with an executor in one handler: each a resume of
    // its own, well inside the 100,000-instruction budget.
    let mut runtime = started(&[(
        "many",
        r#"
        local resolved = 0
        for i = 1, 1000 do
            local promise = Promise.New()
            promise:Resolve(i)
            if promise:GetState() == 'resolved' then resolved = resolved + 1 end
        end
        print('top level ' .. resolved)
        Event.On('many:go', function()
            local list = {}
            for i = 1, 1000 do list[i] = Promise.New(function(resolve) resolve(i) end) end
            print('handler ' .. #list .. ' ' .. list[1000]:GetState())
        end)
        "#,
    )]);
    runtime.fire("event many:go", &[]);
    assert_eq!(
        printed(&mut runtime),
        ["top level 1000", "handler 1000 resolved"]
    );
    clean(&runtime);
}

#[test]
fn a_rejection_nobody_handles_is_the_resource_s_error() {
    let mut runtime = started(&[(
        "lost",
        r#"
        local function forgotten()
            Promise.New():Reject('nobody listens')
        end
        forgotten()
        Promise.New(function() error('broken') end)
        local caught = Promise.New()
        caught:Reject('caught later in the tick')
        caught:Then(nil, function() end)
        Promise.New():Then(function() end)
        Event.On('lost:go', function()
            local awaited = Promise.New()
            awaited:Reject('awaited')
            Thread.Create(function() pcall(function() awaited:Await() end) end)
            local chained = Promise.New()
            chained:Then(function() end)
            chained:Reject('the Then above passes it on, to nobody')
        end)
        "#,
    )]);
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    tick(&mut runtime, 0);
    let errors: Vec<_> = runtime.errors.drain(..).collect();
    assert_eq!(errors.len(), 2, "{errors:#?}");
    assert!(
        errors[0].starts_with(
            "lost/unhandled rejection: nobody listens\nstack traceback:\n\tlost/main.lua:3: in "
        ) && errors[0].contains("lost/main.lua:5: in main chunk"),
        "{}",
        errors[0]
    );
    assert!(
        errors[1]
            .starts_with("lost/unhandled rejection: main.lua line 6: broken\nstack traceback:")
            && errors[1].contains("lost/main.lua:6:"),
        "{}",
        errors[1]
    );
    // Reported once: the next tick has nothing to say.
    tick(&mut runtime, 10);
    clean(&runtime);
    runtime.fire("event lost:go", &[]);
    tick(&mut runtime, 20);
    let errors: Vec<_> = runtime.errors.drain(..).collect();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0].starts_with(
            "lost/unhandled rejection: the Then above passes it on, to nobody\nstack traceback:\n\tlost/main.lua:17:"
        ),
        "{}",
        errors[0]
    );
}

#[test]
fn vectors_are_values() {
    let mut runtime = started(&[(
        "vectors",
        r#"
        local a, b = Vector3(1, 2, 3), Vector3(4, 6, 3)
        assert(a + b == Vector3(5, 8, 6))
        assert(b - a == Vector3(3, 4, 0))
        assert(-a == Vector3(-1, -2, -3))
        assert(a * 2 == Vector3(2, 4, 6) and 2 * a == a * 2)
        assert(b / 2 == Vector3(2, 3, 1.5))
        assert(a ~= b and a == Vector3(1.0, 2.0, 3.0))
        assert(a.x == 1.0 and a.y == 2.0 and a.z == 3.0 and math.type(a.x) == 'float')
        assert(a:Distance(b) == 5.0)
        assert(Vector3(3, 4, 0):Length() == 5.0)
        assert(Vector3(0, 3, 4):Normalized() == Vector3(0, 0.6, 0.8))
        assert(a:Dot(b) == 1 * 4 + 2 * 6 + 3 * 3)
        assert(Vector3(1, 0, 0):Cross(Vector3(0, 1, 0)) == Vector3(0, 0, 1))
        local x, y, z = a:Unpack()
        assert(x == 1 and y == 2 and z == 3)
        assert(a:ToVector2() == Vector2(1, 2))
        assert(Vector4(1, 2, 3, 90):ToVector3() == a)
        assert(Vector2(1, 2) ~= Vector3(1, 2, 0))
        local keyed = {}
        keyed[a] = true
        print(tostring(a), tostring(Vector2(0.25, -1)), Json.Encode(Vector4(1, 2, 3, 4)) ~= nil)
        print(Json.Encode({ position = Vector3(1, 2, 3) }))
        "#,
    )]);
    let log = printed(&mut runtime);
    assert_eq!(log[0], "Vector3(1.0, 2.0, 3.0) Vector2(0.25, -1.0) true");
    let encoded: serde_json::Value = serde_json::from_str(&log[1]).unwrap();
    assert_eq!(
        encoded,
        serde_json::json!({"position": {"x": 1.0, "y": 2.0, "z": 3.0}})
    );
    clean(&runtime);
}

#[test]
fn exports_cross_between_two_resources() {
    let mut runtime = started(&[
        (
            "bank",
            r#"
            local balances = {}
            Resource.Export('Deposit', function(account, amount)
                balances[account] = (balances[account] or 0) + amount
                return balances[account]
            end)
            Resource.Export('Move', function(position) return position + Vector3(0, 0, 1) end)
            Resource.Export('Each', function(fn) return fn(2) + fn(3) end)
            Resource.Export('Slow', function(amount)
                Thread.Wait(100)
                return amount * 2
            end)
            Resource.Export('Later', function(value)
                local promise = Promise.New()
                Timer.After(50, function() promise:Resolve(value) end)
                return promise
            end)
            Resource.Export('Fail', function() error('no funds', 0) end)
            "#,
        ),
        (
            "shop",
            r#"
            local bank = Resource.Import('bank')
            assert(bank.Deposit('ana', 10) == 10 and bank.Deposit('ana', 5) == 15)
            local moved = bank.Move(Vector3(1, 2, 3))
            assert(moved == Vector3(1, 2, 4), tostring(moved))
            assert(bank.Each(function(n) return n * 10 end) == 50)
            local ok, why = pcall(bank.Fail)
            assert(not ok and why == 'no funds', why)
            ok, why = pcall(function() return bank:Deposit('ana', 1) end)
            assert(not ok and why:find("exports are called with a dot", 1, true), why)
            ok, why = pcall(Resource.Import, 'missing')
            assert(not ok and why:find("'missing' is not running", 1, true), why)
            ok, why = pcall(function() return bank.Depost end)
            assert(not ok and why:find("Did you mean 'Deposit'", 1, true), why)
            Thread.Create(function()
                print('slow ' .. bank.Slow(21))
                print('later ' .. bank.Later('value'):Await())
            end)
            "#,
        ),
    ]);
    for ms in (0..=200).step_by(10) {
        tick(&mut runtime, ms);
    }
    assert_eq!(printed(&mut runtime), ["slow 42", "later value"]);
    clean(&runtime);
}

#[test]
fn commands_register_with_their_parameters_and_may_wait() {
    let mut runtime = started(&[(
        "admin",
        r#"
        Command.Register('give', function(player, args, raw, options)
            print(('give %s %s %s %s %s'):format(tostring(player), tostring(args[1]), args[2], raw, tostring(options.loud)))
            Thread.Wait(100)
            print('given')
        end, {
            restricted = true,
            help = 'Gives money',
            params = { { name = 'target', type = 'player' }, { name = 'amount', type = 'number' } },
            options = { { name = 'loud' } },
        })
        local ok, why = pcall(Command.Register, 'bad name', function() end)
        assert(not ok and why:find('one word', 1, true), why)
        ok, why = pcall(Command.Register, 'x', function() end, { restriced = true })
        assert(not ok and why:find("Did you mean 'restricted'", 1, true), why)
        "#,
    )]);
    let commands = runtime.commands();
    assert_eq!(commands.len(), 1);
    assert!(commands[0].restricted);
    assert_eq!(
        commands[0].spec.as_ref().unwrap().usage("give"),
        "give <target> <amount> [--loud]"
    );
    runtime.set_players(&[romevi_script::ScriptPlayer {
        id: 3,
        name: "Ana".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: true,
        account: None,
        health: None,
    }]);
    runtime.command(0, "give 3 50 --loud", true).unwrap();
    assert_eq!(
        printed(&mut runtime),
        ["give nil Player 3 (Ana) 50 give 3 50 --loud true"]
    );
    tick(&mut runtime, 100);
    assert_eq!(printed(&mut runtime), ["given"]);
    assert!(
        runtime.command(5, "give 3 50", false).is_err(),
        "restricted"
    );
    clean(&runtime);
}

#[test]
fn mistakes_say_what_to_write() {
    let mut runtime = started(&[(
        "probe",
        r#"
        local function try(fn) local ok, why = pcall(fn) assert(not ok) print(why) end
        local promise = Promise.New()
        local v = Vector3(1, 2, 3)
        try(function() return Promise.Await(promise) end)
        try(function() return promise.Await() end)
        try(function() return Promise:New() end)
        try(function() return v.X end)
        try(function() v.x = 5 end)
        try(function() return Timer.Every(100, function() end).isActive end)
        try(function() return Thread.Wiat end)
        try(function() Thread.Wait(-1) end)
        try(function() Timer.After('soon', function() end) end)
        try(function() Json.Encode({ promise }) end)
        "#,
    )]);
    let log = printed(&mut runtime);
    let expected = [
        "Promise.Await: call it on a promise, with a colon: promise:Await(...)",
        "Promise.Await: call it on a promise, with a colon: promise:Await(...)",
        "Promise.New: call it on Promise, with a dot: Promise.New(...)",
        "Vector3 has no 'X'. Did you mean 'x'?",
        "Vector3.x cannot be changed: a Vector3 never changes; make a new one",
        "Timer has no 'isActive'. Did you mean 'IsActive'?",
        "Thread has no 'Wiat'. Did you mean 'Wait'?",
        "Thread.Wait: argument 1 (ms) must be 0 or more, not -1",
        "Timer.After: argument 1 (ms) must be a whole number, not a string",
        "Json.Encode: a Promise is not JSON; send what you need of it, such as its id",
    ];
    assert_eq!(log.len(), expected.len(), "{log:#?}");
    for (line, text) in log.iter().zip(expected) {
        // Each at the script's own line, not inside the API.
        assert!(
            line.starts_with("probe/main.lua:") && line.ends_with(text),
            "{line}\nshould end with\n{text}"
        );
    }
    clean(&runtime);
}

#[test]
fn groups_for_settings_permissions_files_json_and_hashes() {
    let mut runtime = Runtime::new();
    runtime.convars().write().unwrap().extend([
        ("max".to_owned(), "48".to_owned()),
        ("ratio".to_owned(), "0.5".to_owned()),
        ("pvp".to_owned(), "off".to_owned()),
        ("motd".to_owned(), "hi".to_owned()),
    ]);
    runtime
        .start(
            &bundle(
                "groups",
                r#"
                assert(Server.GetSetting('max', 32) == 48 and math.type(Server.GetSetting('max', 32)) == 'integer')
                assert(Server.GetSetting('ratio', 1.0) == 0.5)
                assert(Server.GetSetting('pvp', true) == false)
                assert(Server.GetSetting('motd') == 'hi' and Server.GetSetting('motd', 3) == 3)
                assert(Server.GetSetting('missing', 'x') == 'x' and Server.GetSetting('missing') == nil)
                assert(Resource.Name == 'groups')
                assert(Resource.LoadFile('data/hello.txt') == 'hello' and Resource.LoadFile('nope') == nil)
                assert(Permission.IsAllowed('group.admin', 'command') == true)
                assert(Permission.IsAllowed('group.mod', 'romevi.test') == false)
                assert(Resource.IsAllowed('command.give') == false)
                assert(not pcall(Permission.IsAllowed, 'not a principal', 'x'))
                assert(Hash.Of('WEAPON_PISTOL') == 453432689)
                assert(Hash.Model('adder') ~= Hash.Of('adder'))
                local decoded = Json.Decode('{"a":[1,2,null],"b":null}')
                assert(decoded.a[2] == 2 and decoded.b == nil)
                assert(Json.Decode(Json.Encode({ n = 1 })).n == 1)
                assert(not pcall(Json.Decode, '{'))
                print('ok')
                "#,
            ))
        .unwrap();
    assert_eq!(printed(&mut runtime), ["ok"]);
    let record = runtime.records("groups").unwrap().unwrap();
    let names: Vec<&str> = record.iter().map(|class| class.name.as_str()).collect();
    for name in [
        "Command",
        "Event",
        "Handler",
        "Hash",
        "Json",
        "Permission",
        "Promise",
        "Resource",
        "Server",
        "Thread",
        "Timer",
        "Vector2",
        "Vector3",
        "Vector4",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let handler = record.iter().find(|class| class.name == "Handler").unwrap();
    assert!(!handler.global && handler.methods == ["Remove"]);
    let resource = record
        .iter()
        .find(|class| class.name == "Resource")
        .unwrap();
    assert_eq!(
        resource.hooks,
        [
            ("OnStarted".to_owned(), false),
            ("OnStopping".to_owned(), false)
        ]
    );
    clean(&runtime);
}

#[test]
fn handlers_come_off_and_stopping_handlers_cannot_wait() {
    let mut runtime = started(&[(
        "quiet",
        r#"
        local handler = Event.On('quiet:say', function(word) print('said ' .. word) end)
        Event.On('quiet:off', function() print('removed ' .. tostring(handler:Remove()) .. ' ' .. tostring(handler:Remove())) end)
        Resource.OnStopping(function(name)
            local ok, why = pcall(Thread.Wait, 10)
            print('stopping ' .. name .. ' ' .. tostring(ok) .. ' ' .. why)
        end)
        "#,
    )]);
    runtime.fire("event quiet:say", &[serde_json::json!("one")]);
    runtime.fire("event quiet:off", &[]);
    runtime.fire("event quiet:say", &[serde_json::json!("two")]);
    assert_eq!(printed(&mut runtime), ["said one", "removed true false"]);
    assert!(!runtime.listens_to("event quiet:say") && runtime.listens_to("event quiet:off"));
    runtime.stop("quiet").unwrap();
    let log = printed(&mut runtime);
    assert!(
        log[0].starts_with("stopping quiet false")
            && log[0]
                .ends_with("the resource is stopping, so Resource.OnStopping handlers cannot wait"),
        "{log:?}"
    );
    clean(&runtime);
}

#[test]
fn a_failing_handler_is_logged_with_its_traceback_and_the_others_run() {
    let mut runtime = started(&[
        (
            "first",
            r#"
            Event.On('both:go', function() error('broken') end)
            Event.On('both:go', function() print('first still ran') end)
            "#,
        ),
        (
            "second",
            "Event.On('both:go', function() print('second ran') end)",
        ),
    ]);
    runtime.fire("event both:go", &[]);
    assert_eq!(printed(&mut runtime), ["first still ran", "second ran"]);
    assert_eq!(runtime.errors.len(), 1);
    let error = &runtime.errors[0];
    assert!(
        error.starts_with("first/event both:go: main.lua line 2: broken")
            && error.contains("stack traceback:"),
        "{error}"
    );
}

#[test]
fn no_part_of_the_api_takes_another_parts_name_on_p() {
    // The core and every stream's primitives start together: no part replaced another's name.
    let mut runtime = started(&[("plain", "print('started')")]);
    assert_eq!(printed(&mut runtime), ["started"]);
    // A server initializer that sets a name a stream set (3a's playerIds) stops the start.
    let mut runtime = Runtime::new();
    runtime.also_configure(|_, lua| {
        romevi_script::primitives(lua)?.set(
            "playerIds",
            lua.create_function(|_, ()| Ok(Vec::<u64>::new()))?,
        )
    });
    let error = runtime
        .start(&bundle("taker", "print('never')"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(
            "P.playerIds: Runtime::also_configure's initializer 1 replaced what players.rs set"
        ),
        "{error}"
    );
    // Between initializers too: each adds names of its own, and none takes an earlier one's.
    let mut runtime = Runtime::new();
    runtime.configure(|_, lua| romevi_script::primitives(lua)?.set("mine", 1));
    runtime.also_configure(|_, lua| romevi_script::primitives(lua)?.set("yours", 2));
    runtime.start(&bundle("sharing", "print('ok')")).unwrap();
    runtime.also_configure(|_, lua| romevi_script::primitives(lua)?.set("mine", 3));
    let error = runtime
        .start(&bundle("taking", "print('never')"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(
            "P.mine: Runtime::also_configure's initializer 2 replaced what Runtime::configure's initializer set"
        ),
        "{error}"
    );
    assert!(!printed(&mut runtime).iter().any(|line| line == "never"));
}

fn ana(runtime: &mut Runtime) {
    runtime.set_players(&[romevi_script::ScriptPlayer {
        id: 3,
        name: "Ana".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: true,
        account: None,
        health: None,
    }]);
}

fn replies(runtime: &mut Runtime) -> Vec<(u64, String)> {
    runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            Outbound::Reply { player, text, .. } => Some((player, text)),
            _ => None,
        })
        .collect()
}

#[test]
fn what_a_command_returns_answers_whoever_ran_it() {
    let mut runtime = started(&[(
        "replies",
        r#"
        Command.Register('hello', function(player) return 'hi ' .. (player and player.Name or 'console') end)
        Command.Register('later', function() Thread.Wait(100) return 42 end)
        Command.Register('who', function(player) return player end)
        Command.Register('where', function() return Vector3(1, 2, 3) end)
        Command.Register('quiet', function() end)
        Command.Register('empty', function() return '' end)
        Command.Register('wrong', function() return true end)
        Command.Register('long', function() return string.rep('x', 3000) end)
        "#,
    )]);
    ana(&mut runtime);
    runtime.command(3, "hello", false).unwrap();
    runtime.command(0, "hello", true).unwrap();
    runtime.command(3, "who", false).unwrap();
    runtime.command(3, "where", false).unwrap();
    runtime.command(3, "quiet", false).unwrap();
    runtime.command(3, "empty", false).unwrap();
    assert_eq!(
        replies(&mut runtime),
        [
            (3, "hi Ana".to_owned()),
            (0, "hi console".to_owned()),
            (3, "Player 3 (Ana)".to_owned()),
            (3, "Vector3(1.0, 2.0, 3.0)".to_owned()),
        ]
    );
    // After a wait, the answer still goes to who ran it.
    runtime.command(3, "later", false).unwrap();
    assert!(replies(&mut runtime).is_empty());
    tick(&mut runtime, 100);
    assert_eq!(replies(&mut runtime), [(3, "42".to_owned())]);
    // Up to 2048 bytes go.
    runtime.command(0, "long", true).unwrap();
    assert_eq!(replies(&mut runtime)[0].1.len(), 2048);
    // Anything else is a mistake, named.
    let error = runtime.command(3, "wrong", false).unwrap_err().to_string();
    assert!(
        error.contains("Command 'wrong': its handler returned a boolean"),
        "{error}"
    );
    clean(&runtime);
}

/// A runtime whose resources see player 3, Ana, from their first line.
fn with_ana(name: &str, script: &str) -> Runtime {
    let mut runtime = Runtime::new();
    ana(&mut runtime);
    runtime.start(&bundle(name, script)).unwrap();
    runtime
}

#[test]
fn every_class_tells_its_own_objects() {
    let mut runtime = with_ana(
        "kinds",
        r#"
        local promise = Promise.New()
        local timer = Timer.After(1000, function() end)
        print(Promise.Is(promise), Promise.Is({}), Promise.Is(nil), Promise.Is(3))
        print(Timer.Is(timer), Timer.Is(promise), Promise.Is(timer))
        print(Vector3.Is(Vector3(1, 2, 3)), Vector3.Is(Vector2(1, 2)), Vector3.Is({ x = 1, y = 2, z = 3 }))
        print(Vector2.Is(Vector2(1, 2)), Vector4.Is(Vector4(1, 2, 3, 4)))
        print(Player.Is(Player.Get(3)), Player.Is(3), Entity.Is(Player.Get(3)))
        print(Entity.Is(promise), Vehicle.Is(nil), Ped.Is('ped'), Bucket.Is(Bucket.Get(1)))
        local ok, why = pcall(function() return Server.Is end)
        print(ok, why)
        "#,
    );
    let log = printed(&mut runtime);
    assert_eq!(
        log[..6],
        [
            "true false false false",
            "true false false",
            "true false false",
            "true true",
            "true false false",
            "false false false true",
        ]
    );
    // A group has no objects, so no `Is`.
    assert!(
        log[6].starts_with("false ") && log[6].contains("Server has no 'Is'"),
        "{}",
        log[6]
    );
    clean(&runtime);
}
#[test]
fn a_text_param_is_the_rest_of_the_line_as_typed() {
    let mut runtime = started(&[(
        "say",
        r#"
        Command.Register('say', function(player, args, raw, options)
            print(('[%s] [%s] %s'):format(args[1], args[2], tostring(options.loud)))
        end, {
            params = { { name = 'to', type = 'string' }, { name = 'message', type = 'text', optional = true } },
            options = { { name = 'loud' } },
        })
        "#,
    )]);
    runtime
        .command(0, "/say --loud all  hello   there --quiet ", true)
        .unwrap();
    runtime.command(0, "say all", true).unwrap();
    assert_eq!(
        printed(&mut runtime),
        ["[all] [hello   there --quiet] true", "[all] [nil] nil"]
    );
    clean(&runtime);
}

#[test]
fn print_writes_each_value_as_tostring_does() {
    let mut runtime = with_ana(
        "printer",
        r#"
        local shown = setmetatable({}, { __tostring = function() return 'shown' end })
        tostring = function() return 'replaced' end
        print(Vector3(1, 2, 3), shown, 1.5, 2.0, 7, true, nil, 'text')
        print(Player.Get(3), Player.Get(3) ~= nil)
        "#,
    );
    assert_eq!(
        printed(&mut runtime),
        [
            "Vector3(1.0, 2.0, 3.0) shown 1.5 2.0 7 true nil text",
            "Player 3 (Ana) true",
        ]
    );
    clean(&runtime);
}

#[test]
fn a_listed_script_runs_once_however_it_is_required() {
    let files = BTreeMap::from([
        (
            "manifest.toml".into(),
            b"scripts = ['main.lua', 'lib/util.lua', 'late.lua']".to_vec(),
        ),
        (
            "main.lua".into(),
            br#"
            local util = require('lib.util')
            print('main has ' .. util.name .. ' ' .. tostring(util == require('lib/util.lua')))
            Command.Register('late', function() return require('late').name end)
            "#
            .to_vec(),
        ),
        (
            "lib/util.lua".into(),
            b"print('util ran') return { name = 'util' }".to_vec(),
        ),
        (
            "late.lua".into(),
            br#"
            print('late ran')
            Thread.Wait(10)
            print('late has ' .. require('lib.util').name)
            return { name = 'late' }
            "#
            .to_vec(),
        ),
    ]);
    let mut runtime = Runtime::new();
    runtime
        .start(&CachedResource {
            info: resource::ResourceInfo {
                name: "modules".into(),
                version_hash: resource::cache::version_hash(&files),
            },
            files,
        })
        .unwrap();
    // `lib/util.lua` ran when `main.lua` required it, and not again in its turn.
    assert_eq!(
        printed(&mut runtime),
        ["util ran", "main has util true", "late ran"]
    );
    tick(&mut runtime, 10);
    assert_eq!(printed(&mut runtime), ["late has util"]);
    // A script that ran in its turn, and waited, gives what it returned in the end.
    runtime.command(0, "late", true).unwrap();
    assert_eq!(replies(&mut runtime), [(0, "late".to_owned())]);
    clean(&runtime);
}
