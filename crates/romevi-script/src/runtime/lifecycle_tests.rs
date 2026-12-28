// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use mlua::Value;
use romevi_session::resource::cache::CachedResource;
use romevi_session::resource::{ResourceInfo, cache::version_hash};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, atomic::AtomicUsize},
    time::Duration,
};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: version_hash(&files),
        },
        files,
    }
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: "Ana".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}
#[test]
fn identifiers_put_the_portal_account_first() {
    let mut runtime = Runtime::new();
    let player = |id, profile: Option<&str>, account: Option<&str>| ScriptPlayer {
        id,
        name: "Ana".into(),
        identifier: profile.map(|p| format!("romevi:{p}")),
        coords: None,
        dead: None,
        admin: false,
        account: account.map(str::to_owned),
        health: None,
    };
    let both = player(3, Some("77"), Some("3f2a"));
    assert_eq!(both.identifiers(), ["account:3f2a", "romevi:77"]);
    assert_eq!(
        crate::ace::player_principals(&both),
        [
            "player.3",
            "identifier.account:3f2a",
            "identifier.romevi:77"
        ]
    );
    runtime
        .start(&bundle(
            "probe",
            r#"
            Event.On('check', function()
            local all = Player.Get(3):GetIdentifiers()
            assert(#all == 2 and all[1] == 'account:3f2a' and all[2] == 'romevi:77')
            assert(Player.Get(9) == nil, 'no such player')
            local four = Player.Get(4):GetIdentifiers()
            assert(#four == 1 and four[1] == 'romevi:78')
            assert(#Player.Get(5):GetIdentifiers() == 0)
            print('checked')
            end)
        "#,
        ))
        .unwrap();
    runtime.set_players(&[both, player(4, Some("78"), None), player(5, None, None)]);
    assert!(runtime.fire("event check", &[]));
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert!(
        matches!(&runtime.drain()[..], [Outbound::Log { message, .. }] if message == "checked")
    );
}

#[test]
fn a_json_null_is_nil_in_the_api_s_events_page_callbacks_and_exports() {
    let mut runtime = Runtime::new();
    runtime
            .start(
                &bundle(
                    "provider",
                    r#"
            Resource.Export('Nothing', function(given, inside) return NULL, { inner = NULL, seen = given == nil and inside.inner == nil } end)
        "#,
                ))
            .unwrap();
    // mlua's `null` placeholder, as a value could still carry it into a script.
    runtime.resources["provider"]
        .vm
        .lua
        .globals()
        .set("NULL", Value::NULL)
        .unwrap();
    runtime
        .start(&bundle(
            "feed",
            r#"
            Event.On('feed:relayed', function(first, rest)
                relayed = first == nil and rest.inner == nil and rest.kept == 1
            end)
            Nui.OnCallback('picked', function(player, body)
                picked = body.choice == nil
                return {}
            end)
            Command.Register('relay', function()
                Event.Emit('feed:relayed', nil, { inner = nil, kept = 1 })
                local value, table = Resource.Import('provider').Nothing(NULL, { inner = NULL })
                exported = value == nil and table.inner == nil and table.seen
            end)
        "#,
        ))
        .unwrap();
    runtime.resources["feed"]
        .vm
        .lua
        .globals()
        .set("NULL", Value::NULL)
        .unwrap();
    runtime.set_players(&[player(1)]);
    runtime.nui_callback(
        "feed",
        "picked",
        (1, 7),
        &serde_json::json!({"choice": null}),
    );
    runtime.command(0, "relay", true).unwrap();
    // An emitted event is heard at the next tick.
    runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
    runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let lua = &runtime.resources["feed"].vm.lua;
    let read = |code: &str| lua.load(code).eval::<Value>().unwrap();
    for global in [
        "return relayed",
        "return picked",
        "return exported",
        "return Player.Get(99) == nil",
    ] {
        assert_eq!(read(global), Value::Boolean(true), "{global}");
    }
}

#[test]
fn the_api_s_described_commands_options_and_settings() {
    let mut runtime = Runtime::new();
    runtime
        .convars()
        .write()
        .unwrap()
        .insert("greeting".into(), "hi".into());
    runtime
            .start(
                &bundle(
                    "core",
                    r#"
            local got
            Resource.Export('Got', function() return got end)
            Command.Register('heal', function(player, args, raw, options)
                got = { args[1].Id, args[2], options.silent, options.reason, Server.GetSetting('greeting', 'x'),
                        Server.GetSetting('missing', 'fallback'), Server.GetSetting('missing', 7), player == nil }
            end, {
                restricted = true,
                help = 'Heal a player',
                params = { { name = 'player', type = 'player' }, { name = 'amount', type = 'number', optional = true } },
                options = { { name = 'silent' }, { name = 'reason', value = 'text' } },
            })
            Command.Register('plain', function() end)
        "#,
                ))
            .unwrap();
    let hooks = runtime.hooks();
    assert_eq!(
        hooks
            .iter()
            .map(|h| (h.kind, h.name.as_str()))
            .collect::<Vec<_>>(),
        [(HookKind::Command, "heal"), (HookKind::Command, "plain")]
    );
    assert!(runtime.hooks().is_empty(), "read once");
    let commands = runtime.commands();
    assert_eq!(commands.len(), 2);
    assert_eq!(
        commands[0].spec.as_ref().unwrap().usage("heal"),
        "heal <player> [amount] [--silent] [--reason <text>]"
    );
    assert!(commands[0].restricted && commands[1].spec.is_none());
    assert!(!commands[1].restricted);
    runtime.set_players(&[player(3)]);
    let refused = runtime.command(0, "heal 9", true).unwrap_err();
    assert!(
        crate::refusal(&refused).is_some_and(|t| t.contains("usage: heal <player>")),
        "{refused}"
    );
    runtime
        .command(0, "/heal 3 --silent 40 --reason fell", true)
        .unwrap();
    runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
    runtime
            .start(
                &bundle(
                    "probe",
                    r#"
            local got = Resource.Import('core').Got()
            -- The player as a Player; a number as a number.
            assert(got[1] == 3 and got[2] == 40 and math.type(got[2]) == 'integer', 'args without options')
            assert(got[3] == true and got[4] == 'fell', 'options')
            assert(got[5] == 'hi' and got[6] == 'fallback' and got[7] == 7, 'settings')
            assert(got[8], 'the console is no player')
        "#,
                ))
            .unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

fn logs(runtime: &mut Runtime) -> Vec<String> {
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
fn dropping_the_runtime_frees_states_that_hold_each_others_functions() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "provider",
            r#"
            local kept
            Resource.Export('Tools', function()
                return {
                    add = function(a, b) return a + b end,
                    keep = function(fn) kept = fn end,
                    call = function() return kept() end,
                }
            end)
        "#,
        ))
        .unwrap();
    runtime
        .start(&bundle(
            "consumer",
            r#"
            local tools = Resource.Import('provider').Tools()
            tools.keep(function() return tools.add(2, 3) end)
            assert(tools.call() == 5, 'the callback reaches the adder')
            Resource.Export('Fire', function() return tools.call() end)
        "#,
        ))
        .unwrap();
    runtime
        .start(&bundle(
            "probe",
            "assert(Resource.Import('consumer').Fire() == 5)",
        ))
        .unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let states: Vec<mlua::WeakLua> = ["provider", "consumer", "probe"]
        .iter()
        .map(|name| runtime.resources[*name].vm.lua.weak())
        .collect();
    drop(runtime);
    assert!(states.iter().all(|state| state.try_upgrade().is_none()));
}

#[test]
fn a_stopped_provider_is_freed_and_what_others_kept_of_it_refuses() {
    let mut runtime = Runtime::new();
    runtime
            .start(&bundle(
                "provider",
                "Resource.Export('Make', function() return { ping = function() return 'pong' end } end)",
            ))
            .unwrap();
    runtime
        .start(&bundle(
            "consumer",
            r#"
            local made = Resource.Import('provider').Make()
            assert(made.ping() == 'pong')
            Resource.Export('Check', function()
                local ok, why = pcall(made.ping)
                return not ok and tostring(why):find('export resource stopped', 1, true) ~= nil
            end)
        "#,
        ))
        .unwrap();
    let provider = runtime.resources["provider"].vm.lua.weak();
    runtime.stop("provider").unwrap();
    assert!(
        provider.try_upgrade().is_none(),
        "the provider's state is freed"
    );
    assert_eq!(runtime.names(), ["consumer"]);
    runtime
        .start(&bundle(
            "third",
            "assert(Resource.Import('consumer').Check(), 'refused') print('checked')",
        ))
        .unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert_eq!(logs(&mut runtime), ["checked"]);
}

#[test]
fn a_failed_initializer_leaves_nothing_behind() {
    let seen: Arc<Mutex<Vec<mlua::WeakLua>>> = Arc::default();
    let mut runtime = Runtime::new();
    let noted = Arc::clone(&seen);
    runtime.configure(move |_, lua| {
        noted.lock().unwrap().push(lua.weak());
        Err(mlua::Error::runtime("the initializer failed"))
    });
    let script = "Resource.Export('Hello', function() return 'hello' end)";
    let error = runtime.start(&bundle("greeter", script)).unwrap_err();
    assert!(
        error.to_string().contains("the initializer failed"),
        "{error}"
    );
    assert!(runtime.names().is_empty());
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen.iter().all(|state| state.try_upgrade().is_none()));
    }
    runtime.configure(|_, _| Ok(()));
    runtime.start(&bundle("greeter", script)).unwrap();
    runtime
        .start(&bundle(
            "listener",
            "print(Resource.Import('greeter').Hello())",
        ))
        .unwrap();
    assert_eq!(logs(&mut runtime), ["hello"]);
}

#[test]
fn stopping_releases_handlers_threads_and_commands_after_on_stopping() {
    use std::sync::atomic::Ordering;
    let count = Arc::new(AtomicUsize::new(0));
    let mut runtime = Runtime::new();
    let counter = Arc::clone(&count);
    runtime.configure(move |_, lua| {
        let counter = Arc::clone(&counter);
        let counted = lua.create_function(move |_, ()| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })?;
        lua.globals().set("counted", counted)
    });
    let script = r#"
            Resource.OnStopping(function(name) if name == 'worker' then counted() end end)
            Event.On('worker:ping', function() print('pinged') end)
            Thread.Create(function() while true do Thread.Wait(10) end end)
            Command.Register('work', function() print('worked') end)
        "#;
    runtime.start(&bundle("worker", script)).unwrap();
    runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
    runtime.command(0, "work", true).unwrap();
    let worker = runtime.resources["worker"].vm.lua.weak();
    runtime.stop("worker").unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(worker.try_upgrade().is_none(), "the state is freed");
    assert!(
        runtime.command(0, "work", true).is_err(),
        "its command went"
    );
    runtime
        .start(&bundle(
            "worker",
            "Resource.OnStopping(function(name) if name == 'worker' then counted() end end)",
        ))
        .unwrap();
    drop(runtime);
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn a_thread_that_ended_quietly_is_a_debug_line_and_errors_keep_the_last_64() {
    let mut runtime = Runtime::new();
    runtime.record("res/x: (ended quietly) gone\nstack traceback:".to_owned());
    assert!(runtime.errors.is_empty());
    let out = runtime.drain();
    assert!(
        matches!(&out[..], [Outbound::Debug { resource, message }]
                if resource == "res" && message == "a waiting thread ended: gone"),
        "{out:?}"
    );
    for index in 0..65 {
        runtime.record(format!("error {index}"));
    }
    assert_eq!(runtime.errors.len(), 64);
    assert_eq!(runtime.errors.front().map(String::as_str), Some("error 1"));
    assert_eq!(runtime.errors.back().map(String::as_str), Some("error 64"));
}

/// What an in-game function reads is warned of only when a game really lacks it: every name a
/// game's own Lua state has is fine, a server's class is not.
#[test]
fn an_in_game_function_is_warned_only_of_what_a_game_lacks() {
    let mut runtime = Runtime::new();
    let names: Vec<String> = crate::surface::in_game()
        .unwrap()
        .into_iter()
        .map(|global| global.name)
        .filter(|name| !name.contains('.'))
        .collect();
    assert!(names.iter().any(|name| name == "Dui"), "{names:?}");
    let read: String = names
        .iter()
        .map(|name| format!("local _ = {name}\n"))
        .collect();
    let script = |body: &str| format!("local Look = InGameFunction(function()\n{body}end)\n");
    runtime
        .start(&bundle("fine", &script(&format!("{read}local _ = _G\n"))))
        .unwrap();
    assert_eq!(runtime.warnings("fine"), 0, "{:?}", runtime.drain());
    runtime
        .start(&bundle("lacks", &script("local _ = Player\n")))
        .unwrap();
    assert_eq!(runtime.warnings("lacks"), 1);
    let said = runtime.drain().iter().any(|item| {
        matches!(item, Outbound::Log { message, .. }
            if message.contains("reads `Player`, which a game does not have"))
    });
    assert!(said);
}
