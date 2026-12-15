// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::{Outbound, Runtime, manifest::Manifest};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;

/// A resource of one script.
fn bundle(name: &str, script: &str) -> CachedResource {
    with_manifest(name, "script 'main.lua'", script)
}

fn with_manifest(name: &str, manifest: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        ("manifest.lua".into(), manifest.as_bytes().to_vec()),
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
fn print_is_owned_bounded_and_uses_tostring_without_exposing_addresses() {
    // Given a resource that prints control characters, a table with `__tostring`, a plain table,
    // a function and a float.
    let mut runtime = Runtime::new();
    // When its actual Lua initializer runs.
    runtime
        .start(&bundle(
            "logger",
            r#"
        local value=setmetatable({}, {__tostring=function() return 'shown\nhere' end})
        print('hello\nworld', value, {}, print, 42, 2.0)
        print(string.rep('x', 4000))
    "#,
        ))
        .unwrap();
    // Then output is attributed, single-line and bounded, and no address is written.
    let events = runtime.drain();
    assert!(
        matches!(&events[0],Outbound::Log{resource,message} if resource=="logger"&&message=="hello world shown here <table> <function> 42 2.0"),
        "{events:?}"
    );
    assert!(
        matches!(&events[1],Outbound::Log{resource,message} if resource=="logger"&&message.len()==2048)
    );
    // A `__tostring` that fails is the script's own error, raised where it printed.
    let error = Runtime::new()
        .start(&bundle(
            "broken",
            "print(setmetatable({}, {__tostring=function() error('no text') end}))",
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("no text"), "{error}");
}

#[test]
fn sandbox_blocks_host_access_and_bytecode_but_keeps_lua54() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "safe",
            r#"
        assert(_VERSION == 'Lua 5.4')
        assert(io == nil and debug == nil and package == nil and load == nil and dofile == nil)
        -- `require` finds only the resource's own scripts; `os` tells only the time.
        assert(not pcall(require, 'secret') and string.dump == nil)
        assert(os.execute == nil and os.getenv == nil and os.exit == nil and os.remove == nil)
        assert((7 // 2) == 3 and (3 << 1) == 6)
    "#,
        ))
        .unwrap();
    let mut bytecode = bundle("bytecode", "");
    bytecode
        .files
        .insert("main.lua".into(), vec![0x1b, b'L', b'u', b'a', 0x54]);
    assert!(runtime.start(&bytecode).is_err());
    assert!(Manifest::parse(b"script '../secret.lua'").is_err());
    assert!(Manifest::parse(b"while true do end").is_err());
}

#[test]
fn instruction_and_memory_limits_isolate_a_runaway_resource() {
    let mut runtime = Runtime::new();
    assert!(
        runtime
            .start(&bundle(
                "spin",
                "while true do pcall(function() while true do end end) end"
            ))
            .is_err()
    );
    assert!(
        runtime
            .start(&bundle(
                "memory",
                "local value = string.rep('x', 32 * 1024 * 1024)"
            ))
            .is_err()
    );
    runtime.start(&bundle("alive", "print('alive')")).unwrap();
    assert!(
        matches!(runtime.drain().as_slice(), [Outbound::Log { resource, message }] if resource == "alive" && message == "alive")
    );
}

#[test]
fn shared_object_exports_keep_functions_across_resource_states() {
    let mut runtime = Runtime::new();
    runtime.start(&bundle("core", "local count=0; Resource.Export('GetSharedObject',function() return { add=function(n) count=count+n; return count end } end)")).unwrap();
    runtime.start(&bundle("consumer", "local core=Resource.Import('core').GetSharedObject(); assert(core.add(4)==4); assert(core.add(3)==7)")).unwrap();
    runtime.stop("consumer").unwrap();
    runtime
        .start(&bundle(
            "consumer",
            "local core=Resource.Import('core').GetSharedObject(); assert(core.add(2)==9)",
        ))
        .unwrap();
}

/// A resource is standard Lua 5.4: other dialects' additions are syntax errors.
#[test]
fn a_resource_is_standard_lua() {
    let plain = bundle("plain", "local a = 1 a += 1");
    assert!(Runtime::new().start(&plain).is_err());
}
