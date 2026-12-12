use romevi_script::{Outbound, Runtime, Side, manifest::Manifest};
use romevi_session::resource::{self, Event, cache::CachedResource};
use std::{collections::BTreeMap, time::Duration};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.lua".into(),
            b"client_script 'main.lua'\nlegacy_client_scripts 'yes'".to_vec(),
        ),
        ("main.lua".into(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

#[test]
fn print_is_owned_bounded_and_does_not_run_table_metamethods() {
    // Given a resource that prints control characters and a hostile table tostring.
    let mut runtime = Runtime::new(Side::Client);
    // When its actual Lua initializer runs.
    runtime
        .start(
            &bundle(
                "logger",
                r#"
        local value=setmetatable({}, {__tostring=function() error('must not execute') end})
        print('hello\nworld', value, 42)
        print(string.rep('x', 4000))
    "#,
            ),
            None,
        )
        .unwrap();
    // Then output is attributed, single-line and bounded without exposing addresses.
    let events = runtime.drain();
    assert!(
        matches!(&events[0],Outbound::Log{resource,message} if resource=="logger"&&message=="hello world <table> 42")
    );
    assert!(
        matches!(&events[1],Outbound::Log{resource,message} if resource=="logger"&&message.len()==2048)
    );
}

#[test]
fn named_natives_receive_the_runtime_owner_and_stop_releases_it() {
    use romevi_script::Game;
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Bridge(Mutex<Vec<(String, u64)>>);
    impl Game for Bridge {
        fn invoke(
            &self,
            _: u64,
            _: Vec<serde_json::Value>,
        ) -> Result<Vec<serde_json::Value>, String> {
            Err("legacy denied".into())
        }
        fn invoke_for(
            &self,
            name: &str,
            operation: u64,
            _: Vec<serde_json::Value>,
        ) -> Result<Vec<serde_json::Value>, String> {
            self.0.lock().unwrap().push((name.into(), operation));
            Ok(vec![serde_json::json!(17)])
        }
        fn release_resource(&self, name: &str) -> Result<(), String> {
            self.0.lock().unwrap().push((name.into(), 0));
            Ok(())
        }
    }
    // Given a game bridge and actual resource VM.
    let bridge = Arc::new(Bridge::default());
    let mut runtime = Runtime::new(Side::Client);
    runtime
        .start(
            &bundle("owner", "assert(AddBlipForCoord(1,2,3)==17)"),
            Some(bridge.clone()),
        )
        .unwrap();
    // When the resource stops.
    runtime.stop("owner").unwrap();
    // Then calls and cleanup retain the runtime-assigned resource identity.
    assert_eq!(
        *bridge.0.lock().unwrap(),
        vec![
            ("owner".into(), romevi_script::native::ADD_BLIP_FOR_COORD),
            ("owner".into(), 0)
        ]
    );
}

#[test]
fn sandbox_blocks_host_access_and_bytecode_but_keeps_lua54() {
    let mut runtime = Runtime::new(Side::Client);
    runtime
        .start(
            &bundle(
                "safe",
                r#"
        assert(_VERSION == 'Lua 5.4')
        assert(io == nil and debug == nil and package == nil and load == nil and dofile == nil)
        assert(os.execute == nil and os.remove == nil and os.getenv == nil)
        assert(type(os.time()) == 'number')
        assert(not pcall(require, '../outside'))
        assert((7 // 2) == 3 and (3 << 1) == 6)
    "#,
            ),
            None,
        )
        .unwrap();
    let mut bytecode = bundle("bytecode", "");
    bytecode
        .files
        .insert("main.lua".into(), vec![0x1b, b'L', b'u', b'a', 0x54]);
    assert!(runtime.start(&bytecode, None).is_err());
    assert!(Manifest::parse(b"client_script '../secret.lua'").is_err());
    assert!(Manifest::parse(b"while true do end").is_err());
}

#[test]
fn instruction_and_memory_limits_isolate_a_runaway_resource() {
    let mut runtime = Runtime::new(Side::Client);
    assert!(
        runtime
            .start(
                &bundle(
                    "spin",
                    "while true do pcall(function() while true do end end) end"
                ),
                None
            )
            .is_err()
    );
    assert!(
        runtime
            .start(
                &bundle("memory", "local value = string.rep('x', 32 * 1024 * 1024)"),
                None
            )
            .is_err()
    );
    runtime
        .start(&bundle("alive", "TriggerServerEvent('alive', true)"), None)
        .unwrap();
    assert!(
        matches!(runtime.drain().as_slice(), [Outbound::Server(event)] if event.name == "alive")
    );
}

#[test]
fn net_registration_source_reset_and_scheduled_threads_are_observed() {
    let mut runtime = Runtime::new(Side::Client);
    runtime
        .start(
            &bundle(
                "events",
                r#"
        AddEventHandler('private', function() error('network reached local handler') end)
        RegisterNetEvent('ping', function(value) TriggerServerEvent('pong', source, value) end)
        RegisterNetEvent('bad', function() error('isolated handler') end)
        CreateThread(function() Wait(10); TriggerServerEvent('timer', source) end)
        SetTimeout(20, function() TriggerServerEvent('timeout') end)
    "#,
            ),
            None,
        )
        .unwrap();
    runtime.dispatch(&Event::new("private", vec![]).unwrap(), Some(5));
    assert!(runtime.errors.is_empty());
    runtime.dispatch(&Event::new("bad", vec![]).unwrap(), Some(5));
    assert_eq!(runtime.errors.len(), 1);
    runtime.dispatch(
        &Event::new("ping", vec![serde_json::json!(42)]).unwrap(),
        Some(7),
    );
    match runtime.drain().remove(0) {
        Outbound::Server(event) => assert_eq!(
            event.args,
            vec![serde_json::json!(7), serde_json::json!(42)]
        ),
        _ => panic!("expected pong"),
    }
    runtime.tick(Duration::ZERO, Duration::from_secs(1));
    assert!(runtime.drain().is_empty());
    runtime.tick(Duration::from_millis(10), Duration::from_secs(1));
    match runtime.drain().remove(0) {
        Outbound::Server(event) => assert_eq!(event.args, vec![serde_json::json!(0)]),
        _ => panic!("expected timer"),
    }
    runtime.tick(Duration::from_millis(20), Duration::from_secs(1));
    assert!(
        matches!(runtime.drain().as_slice(), [Outbound::Server(event)] if event.name == "timeout")
    );
}

#[test]
fn shared_object_exports_keep_functions_across_resource_states() {
    let mut runtime = Runtime::new(Side::Client);
    runtime.start(&bundle("core", "local count=0; exports('getSharedObject',function() return { add=function(n) count=count+n; return count end } end)"), None).unwrap();
    runtime.start(&bundle("consumer", "local core=exports.core:getSharedObject(); assert(core.add(4)==4); assert(core.add(3)==7)"), None).unwrap();
    runtime.stop("consumer").unwrap();
    runtime
        .start(
            &bundle(
                "consumer",
                "local core=exports.core:getSharedObject(); assert(core.add(2)==9)",
            ),
            None,
        )
        .unwrap();
}

/// What a FiveM client script finds in a player's game under `legacy_client_scripts 'yes'`.
#[test]
fn a_legacy_client_script_runs_as_it_was_written_for_fivem() {
    use romevi_script::Game;
    use std::sync::{Arc, Mutex};
    const PED: &str = "000000000000000000000000000000A1";
    /// A game that records what it is asked to run, in the form the server sends it too.
    #[derive(Default)]
    struct Fake(Mutex<Vec<(u64, Vec<serde_json::Value>)>>);
    impl Game for Fake {
        fn invoke(
            &self,
            hash: u64,
            args: Vec<serde_json::Value>,
        ) -> Result<Vec<serde_json::Value>, String> {
            let native = romevi_session::natives::table().by_hash(hash).unwrap();
            self.0.lock().unwrap().push((hash, args));
            Ok(match native.name {
                "PLAYER_PED_ID" => vec![serde_json::json!(PED)],
                "GET_ENTITY_COORDS" => vec![serde_json::json!({"x": 1.0, "y": 2.0, "z": 3.0})],
                "GET_ENTITY_HEALTH" => vec![serde_json::json!(200)],
                _ => vec![],
            })
        }
    }
    let game = Arc::new(Fake::default());
    let mut runtime = Runtime::new(Side::Client);
    runtime
        .start(
            &bundle(
                "legacy",
                r#"
        -- Natives by name, in either spelling, and by hash.
        local ped = PlayerPedId()
        local coords = GetEntityCoords(ped)
        assert(coords == vector3(1.0, 2.0, 3.0) and coords.x == 1.0)
        assert(GET_ENTITY_HEALTH(ped) == 200)
        assert(Citizen.InvokeNative('GET_ENTITY_HEALTH', ped) == 200)
        SetEntityCoords(ped, coords + vector3(0.0, 0.0, 1.0), false, false, false, false)
        -- A global that is no native is still nil, and a script's own function wins.
        assert(NoSuchNativeAnywhere == nil and ESX == nil)
        function GetEntityHealth() return 1 end
        assert(GetEntityHealth() == 1)
        -- Vectors.
        local a, b = vector3(1, 2, 2), vec3(1, 2, 2)
        assert(a == b and #a == 3.0 and #(a - vector3(1, 2, 0)) == 2.0)
        assert((a * 2).z == 4.0 and (-a).x == -1.0 and (a / 2).y == 1.0)
        assert(vector4(1, 2, 3, 90).w == 90.0 and vector4(1, 2, 3, 4).xyz == a + vector3(0, 0, 1))
        assert(tostring(vector2(1, 2.5)) == 'vector2(1, 2.5)' and vec(1, 2, 3) == vector3(1, 2, 3))
        assert(json.encode(vector3(1, 2, 3)):find('"z":3') ~= nil)
        -- CfxLua.
        local count = 0
        count += `adder` == GetHashKey('adder') and 2 or 0
        local config
        assert(count == 2 and config?.debug == nil)
        -- Threads, timers, events.
        assert(Citizen.CreateThread == CreateThread and Citizen.Wait == Wait)
        assert(type(Citizen.SetTimeout) == 'function' and type(Citizen.Trace) == 'function')
        RegisterNetEvent('legacy:reply', function(n) Reply = n end)
        for _, name in ipairs({ 'AddEventHandler', 'TriggerEvent', 'TriggerServerEvent', 'print',
            'GetCurrentResourceName', 'LoadResourceFile', 'SetTimeout' }) do
            assert(type(_G[name]) == 'function', name)
        end
        assert(type(json) == 'table' and exports ~= nil)
        assert(LoadResourceFile(GetCurrentResourceName(), 'main.lua'):find('legacy:reply'))
        -- The server's, not the game's.
        for _, name in ipairs({ 'SetNuiFocus', 'SendNUIMessage', 'RegisterNUICallback',
            'RegisterCommand', 'RegisterKeyMapping' }) do
            assert(_G[name] == nil, name)
        end
        CreateThread(function()
            Wait(0)
            TriggerServerEvent('legacy:hello', count)
        end)
    "#,
            ),
            Some(game.clone()),
        )
        .unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    runtime.tick(Duration::from_millis(1), Duration::from_millis(50));
    runtime.tick(Duration::from_millis(2), Duration::from_millis(50));
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert!(runtime.drain().iter().any(|out| matches!(
        out,
        Outbound::Server(Event { name, .. }) if name == "legacy:hello"
    )));
    // The game got the natives in the checked form: an entity as its id, the vector whole.
    let calls = game.0.lock().unwrap();
    let names: Vec<_> = calls
        .iter()
        .map(|(hash, _)| {
            romevi_session::natives::table()
                .by_hash(*hash)
                .unwrap()
                .name
        })
        .collect();
    assert_eq!(
        names,
        [
            "PLAYER_PED_ID",
            "GET_ENTITY_COORDS",
            "GET_ENTITY_HEALTH",
            "GET_ENTITY_HEALTH",
            "SET_ENTITY_COORDS"
        ]
    );
    assert_eq!(calls[4].1[0], serde_json::json!(PED));
    assert_eq!(
        calls[4].1[1],
        serde_json::json!({"x": 1.0, "y": 2.0, "z": 4.0})
    );
}

/// The syntax additions are for legacy resources only: a ROME VI resource is standard Lua.
#[test]
fn cfxlua_syntax_is_not_read_without_the_legacy_setting() {
    let mut plain = bundle("plain", "local a = 1 a += 1");
    plain
        .files
        .insert("manifest.lua".into(), b"server_script 'main.lua'".to_vec());
    assert!(Runtime::new(Side::Server).start(&plain, None).is_err());
    let mut legacy = bundle("old", "local a = 1 a += 1 assert(a == 2 and `adder`)");
    legacy.files.insert(
        "manifest.lua".into(),
        b"server_script 'main.lua'\nlegacy_client_scripts 'yes'".to_vec(),
    );
    Runtime::new(Side::Server).start(&legacy, None).unwrap();
}
