use romevi_script::{Outbound, Runtime, Side, manifest::Manifest};
use romevi_session::resource::{self, Event, cache::CachedResource};
use std::{collections::BTreeMap, time::Duration};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.lua".into(), b"client_script 'main.lua'".to_vec()),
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
        fn player_ped(&self) -> u64 {
            1
        }
        fn coords(&self, _: u64) -> Result<[f32; 3], String> {
            Ok([0.0; 3])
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
