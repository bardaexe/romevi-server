use std::{collections::BTreeMap, time::Duration};
use darner_script::{Runtime, Side, Outbound, manifest::Manifest};
use darner_session::resource::{self, Event, cache::CachedResource};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("fxmanifest.lua".into(), b"client_script 'main.lua'".to_vec()),
        ("main.lua".into(), script.as_bytes().to_vec()),
    ]);
    CachedResource { info: resource::ResourceInfo { name: name.into(), version_hash: resource::cache::version_hash(&files) }, files }
}

#[test]
fn sandbox_blocks_host_access_and_bytecode_but_keeps_lua54() {
    let mut runtime = Runtime::new(Side::Client);
    runtime.start(&bundle("safe", r#"
        assert(_VERSION == 'Lua 5.4')
        assert(io == nil and debug == nil and package == nil and load == nil and dofile == nil)
        assert(os.execute == nil and os.remove == nil and os.getenv == nil)
        assert(type(os.time()) == 'number')
        assert(not pcall(require, '../outside'))
        assert((7 // 2) == 3 and (3 << 1) == 6)
    "#), None).unwrap();
    let mut bytecode = bundle("bytecode", "");
    bytecode.files.insert("main.lua".into(), vec![0x1b, b'L', b'u', b'a', 0x54]);
    assert!(runtime.start(&bytecode, None).is_err());
    assert!(Manifest::parse(b"client_script '../secret.lua'").is_err());
    assert!(Manifest::parse(b"while true do end").is_err());
}

#[test]
fn instruction_and_memory_limits_isolate_a_runaway_resource() {
    let mut runtime = Runtime::new(Side::Client);
    assert!(runtime.start(&bundle("spin", "while true do pcall(function() while true do end end) end"), None).is_err());
    assert!(runtime.start(&bundle("memory", "local value = string.rep('x', 32 * 1024 * 1024)"), None).is_err());
    runtime.start(&bundle("alive", "TriggerServerEvent('alive', true)"), None).unwrap();
    assert!(matches!(runtime.drain().as_slice(), [Outbound::Server(event)] if event.name == "alive"));
}

#[test]
fn net_registration_source_reset_and_scheduled_threads_are_observed() {
    let mut runtime = Runtime::new(Side::Client);
    runtime.start(&bundle("events", r#"
        AddEventHandler('private', function() error('network reached local handler') end)
        RegisterNetEvent('ping', function(value) TriggerServerEvent('pong', source, value) end)
        RegisterNetEvent('bad', function() error('isolated handler') end)
        CreateThread(function() Wait(10); TriggerServerEvent('timer', source) end)
        SetTimeout(20, function() TriggerServerEvent('timeout') end)
    "#), None).unwrap();
    runtime.dispatch(&Event::new("private", vec![]).unwrap(), Some(5));
    assert!(runtime.errors.is_empty());
    runtime.dispatch(&Event::new("bad", vec![]).unwrap(), Some(5));
    assert_eq!(runtime.errors.len(), 1);
    runtime.dispatch(&Event::new("ping", vec![serde_json::json!(42)]).unwrap(), Some(7));
    match runtime.drain().remove(0) {
        Outbound::Server(event) => assert_eq!(event.args, vec![serde_json::json!(7), serde_json::json!(42)]),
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
    assert!(matches!(runtime.drain().as_slice(), [Outbound::Server(event)] if event.name == "timeout"));
}

#[test]
fn shared_object_exports_keep_functions_across_resource_states() {
    let mut runtime = Runtime::new(Side::Client);
    runtime.start(&bundle("dar_core", "local count=0; exports('getSharedObject',function() return { add=function(n) count=count+n; return count end } end)"), None).unwrap();
    runtime.start(&bundle("consumer", "local DAR=exports.dar_core:getSharedObject(); assert(DAR.add(4)==4); assert(DAR.add(3)==7)"), None).unwrap();
    runtime.stop("consumer").unwrap();
    runtime.start(&bundle("consumer", "local DAR=exports.dar_core:getSharedObject(); assert(DAR.add(2)==9)"), None).unwrap();
}
