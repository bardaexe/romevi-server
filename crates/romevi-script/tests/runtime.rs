// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::{Outbound, Runtime, manifest::Manifest};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;
use std::time::Duration;

/// A resource of these files.
fn files(name: &str, files: &[(&str, &[u8])]) -> CachedResource {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
        .collect();
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn bundle(name: &str, script: &str) -> CachedResource {
    files(
        name,
        &[
            ("manifest.toml", b"scripts = ['main.lua']"),
            ("main.lua", script.as_bytes()),
        ],
    )
}

/// A resource with this manifest and these scripts.
fn with_manifest(name: &str, manifest: &str, scripts: &[(&str, &str)]) -> CachedResource {
    let mut all = vec![("manifest.toml", manifest.as_bytes())];
    all.extend(scripts.iter().map(|(path, text)| (*path, text.as_bytes())));
    files(name, &all)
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

/// A resource is Pluto: Lua's syntax and Pluto's additions to it.
#[test]
fn a_resource_is_pluto() {
    let mut runtime = Runtime::new();
    let script = r#"
        local a = 1
        a += 1
        local twice = |x| -> x * 2
        local class Car
            wheels = 4
        end
        switch a do
            case 2: print($"{twice(a)} {(new Car()).wheels}")
        end
    "#;
    runtime.start(&bundle("plain", script)).unwrap();
    assert_eq!(logs(&mut runtime), ["4 4"]);
}

/// A script, a required one and the manifest saved by a Windows editor with a byte order mark.
#[test]
fn files_saved_with_a_byte_order_mark_run() {
    let marked = |text: &str| [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat();
    let manifest = marked("scripts = ['main.lua', 'lib.lua']");
    let main = marked("print('main has ' .. require('lib').name)");
    let lib = marked("return { name = 'lib' }");
    let resource = files(
        "marked",
        &[
            ("manifest.toml", &manifest),
            ("main.lua", &main),
            ("lib.lua", &lib),
        ],
    );
    let mut runtime = Runtime::new();
    runtime.start(&resource).unwrap();
    assert_eq!(logs(&mut runtime), ["main has lib"]);
}

#[test]
fn print_writes_one_line_of_what_tostring_gives() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "printer",
            r#"
            local shown = setmetatable({}, { __tostring = function() return 'shown\nhere' end })
            print('hello\nworld', shown, {}, print, 42, 2.0)
            print(('x'):rep(4000))
            "#,
        ))
        .unwrap();
    let out = runtime.drain();
    match &out[..] {
        [
            Outbound::Log { resource, message },
            Outbound::Log {
                message: long,
                resource: same,
            },
        ] => {
            assert_eq!((resource.as_str(), same.as_str()), ("printer", "printer"));
            assert_eq!(message, "hello world shown here <table> <function> 42 2.0");
            assert_eq!(long.len(), 2048);
        }
        other => panic!("{other:?}"),
    }
    let failing = bundle(
        "failing",
        "print(setmetatable({}, { __tostring = function() error('no words for this') end }))",
    );
    let error = Runtime::new().start(&failing).unwrap_err();
    assert!(error.to_string().contains("no words for this"), "{error}");
}

#[test]
fn the_sandbox_has_no_way_out_and_no_bytecode() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "sandboxed",
            r#"
            assert(_VERSION == 'Lua 5.5' and _PVERSION == 'Pluto 0.14.0')
            assert(io == nil and debug == nil and package == nil and load == nil and dofile == nil)
            assert(not pcall(require, 'secret'))
            assert(string.dump == nil)
            assert(os.execute == nil and os.getenv == nil and os.exit == nil and os.remove == nil)
            assert(7 // 2 == 3 and 1 << 4 == 16 and 256 >> 4 == 16)
            print('inside')
            "#,
        ))
        .unwrap();
    assert_eq!(logs(&mut runtime), ["inside"]);
    let bytecode = files(
        "compiled",
        &[
            ("manifest.toml", b"scripts = ['main.lua']"),
            ("main.lua", b"\x1bLua\x54\x00\x19\x93\r\n\x1a\n"),
        ],
    );
    assert!(runtime.start(&bytecode).is_err());
    assert!(Manifest::parse(b"scripts = ['../secret.lua']").is_err());
    assert!(Manifest::parse(b"while true do end").is_err());
}

#[test]
fn a_resource_that_runs_too_long_or_takes_too_much_memory_does_not_start() {
    let mut runtime = Runtime::new();
    let spinner = bundle(
        "spinner",
        "while true do pcall(function() while true do end end) end",
    );
    assert!(runtime.start(&spinner).is_err());
    let hoarder = bundle("hoarder", "local s = ('x'):rep(32 * 1024 * 1024)");
    assert!(runtime.start(&hoarder).is_err());
    runtime.start(&bundle("alive", "print('alive')")).unwrap();
    assert_eq!(runtime.names(), ["alive"]);
    assert!(matches!(&runtime.drain()[..], [Outbound::Log { message, .. }] if message == "alive"));
}

#[test]
fn an_exported_object_keeps_its_state_in_the_resource_that_made_it() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "core",
            r#"
            local total = 0
            Resource.Export('Counter', function()
                return { add = function(n) total = total + n return total end }
            end)
            "#,
        ))
        .unwrap();
    let consumer = |script: &str| bundle("consumer", script);
    runtime
        .start(&consumer(
            "local counter = Resource.Import('core').Counter() print(counter.add(4)) print(counter.add(3))",
        ))
        .unwrap();
    assert_eq!(logs(&mut runtime), ["4", "7"]);
    runtime.stop("consumer").unwrap();
    runtime
        .start(&consumer("print(Resource.Import('core').Counter().add(2))"))
        .unwrap();
    assert_eq!(logs(&mut runtime), ["9"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn require_runs_a_listed_script_once_and_nothing_else() {
    let mut runtime = Runtime::new();
    let modules = with_manifest(
        "modules",
        "scripts = ['a.lua', 'lib/b.lua', 'flaky.lua']",
        &[
            (
                "a.lua",
                r#"
                local first = require('lib.b')
                assert(require('lib/b.lua') == first and first.name == 'b')
                local ok, why = pcall(require, 'c')
                assert(not ok and tostring(why):find('require is limited to declared resource scripts', 1, true), tostring(why))
                assert(not pcall(require, 'flaky'))
                assert(require('flaky') == 'second time' and attempts == 2)
                Command.Register('runs', function() print(runs .. ' ' .. attempts) end)
                "#,
            ),
            ("lib/b.lua", "runs = (runs or 0) + 1 return { name = 'b' }"),
            (
                "flaky.lua",
                "attempts = (attempts or 0) + 1 if attempts == 1 then error('first time') end return 'second time'",
            ),
            ("c.lua", "print('never')"),
        ],
    );
    runtime.start(&modules).unwrap();
    runtime.command(0, "runs", true).unwrap();
    assert_eq!(logs(&mut runtime), ["1 2"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn commands_are_found_by_name_and_restricted_ones_need_rights() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "admin",
            r#"
            Command.Register('secret', function() print('secret') end, { restricted = true })
            Command.Register('hello', function() print('hello') end)
            "#,
        ))
        .unwrap();
    let refused = |runtime: &mut Runtime, source, line: &str, authorized| {
        runtime
            .command(source, line, authorized)
            .unwrap_err()
            .to_string()
    };
    assert!(refused(&mut runtime, 0, &"x".repeat(4097), true).contains("command length limit"));
    assert!(refused(&mut runtime, 0, "nothing here", true).contains("unknown command"));
    assert!(refused(&mut runtime, 5, "secret", false).contains("restricted command"));
    runtime.command(0, "secret", false).unwrap();
    runtime.command(0, "/hello", true).unwrap();
    runtime.command(0, "  hello  and more", true).unwrap();
    assert_eq!(logs(&mut runtime), ["secret", "hello", "hello"]);
}

#[test]
fn a_tick_without_time_runs_no_thread() {
    let mut runtime = Runtime::new();
    for name in ["one", "two"] {
        let script = format!(
            "Thread.Create(function() while true do print('{name}') Thread.Wait(0) end end)"
        );
        runtime.start(&bundle(name, &script)).unwrap();
    }
    runtime.tick(Duration::from_millis(10), Duration::ZERO);
    assert!(logs(&mut runtime).is_empty());
    runtime.tick(Duration::from_millis(20), Duration::from_millis(100));
    let mut printed = logs(&mut runtime);
    printed.sort();
    assert_eq!(printed, ["one", "two"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

/// A budget no tick of these small scripts runs out of: every resource gets its turn.
const AMPLE_BUDGET: Duration = Duration::from_secs(3600);

/// A resource whose thread tells `core` each time it runs.
fn taking_turns(name: &str) -> CachedResource {
    let script = format!(
        "Thread.Create(function() local turn = Resource.Import('core').Turn \
         while true do Thread.Wait(0) turn('{name}') end end)"
    );
    bundle(name, &script)
}

/// The resources whose threads ran in the last tick, in the order they ran.
fn turns(runtime: &mut Runtime) -> Vec<String> {
    logs(runtime);
    runtime.command(0, "turns", true).unwrap();
    logs(runtime)
}

/// A tick runs the resources in name order, not the order they started in, and a resource that
/// stops or starts between ticks leaves or joins that order.
#[test]
fn a_tick_runs_the_resources_in_name_order() {
    let mut runtime = Runtime::new();
    runtime
        .start(&bundle(
            "core",
            r#"
            local seen = {}
            Resource.Export('Turn', function(name) seen[#seen + 1] = name end)
            Command.Register('turns', function() print(table.concat(seen, ' ')) seen = {} end)
            "#,
        ))
        .unwrap();
    for name in ["charlie", "alpha", "bravo"] {
        runtime.start(&taking_turns(name)).unwrap();
    }
    runtime.tick(Duration::from_millis(10), AMPLE_BUDGET);
    turns(&mut runtime);
    runtime.tick(Duration::from_millis(20), AMPLE_BUDGET);
    assert_eq!(turns(&mut runtime), ["alpha bravo charlie"]);
    runtime.stop("bravo").unwrap();
    runtime.start(&taking_turns("able")).unwrap();
    runtime.tick(Duration::from_millis(30), AMPLE_BUDGET);
    turns(&mut runtime);
    runtime.tick(Duration::from_millis(40), AMPLE_BUDGET);
    assert_eq!(turns(&mut runtime), ["able alpha charlie"]);
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

/// `Timer.ServerNow` reads the clock the host gave, at each call; without one it is the
/// runtime's own clock, wrapping at 2^32 milliseconds as the server's does.
#[test]
fn the_server_s_clock_is_the_hosts_or_the_runtimes_own() {
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };
    /// What the host's clock says, then later.
    const FIRST: u32 = 4_000_000_000;
    const LATER: u32 = 7;
    let clock = Arc::new(AtomicU32::new(FIRST));
    let mut runtime = Runtime::new();
    let given = Arc::clone(&clock);
    runtime.use_server_clock(move || given.load(Ordering::Relaxed));
    runtime
        .start(&bundle(
            "clock",
            "Event.On('clock', function() print(Timer.ServerNow()) end)",
        ))
        .unwrap();
    runtime.fire("event clock", &[]);
    clock.store(LATER, Ordering::Relaxed);
    runtime.fire("event clock", &[]);
    assert_eq!(logs(&mut runtime), [FIRST.to_string(), LATER.to_string()]);

    let mut own = Runtime::new();
    own.start(&bundle(
        "clock",
        "Event.On('clock', function() print(Timer.ServerNow()) end)",
    ))
    .unwrap();
    let past_the_wrap = (1u64 << 32) + 25;
    own.tick(
        Duration::from_millis(past_the_wrap),
        Duration::from_millis(100),
    );
    own.fire("event clock", &[]);
    assert_eq!(logs(&mut own), ["25"]);
}
