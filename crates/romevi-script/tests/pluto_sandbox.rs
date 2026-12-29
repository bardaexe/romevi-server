// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource's state holds of Pluto and what it does not, on the server and in a player's
//! game, and how a resource's files are found.
use romevi_script::{Outbound, Runtime, Sandbox, surface};
use romevi_session::resource::{ResourceInfo, cache::CachedResource};
use std::sync::{Arc, atomic::AtomicUsize};

/// One run's instructions.
const BUDGET: usize = 100_000;
/// The names each side keeps, one a line.
const PIN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/script-globals.txt"
);

fn states(compatible: bool) -> [(&'static str, Sandbox); 2] {
    let budget = || Arc::new(AtomicUsize::new(BUDGET));
    [
        (
            "server",
            Sandbox::with_budget(budget(), compatible).unwrap(),
        ),
        ("game", Sandbox::for_game(budget(), compatible).unwrap()),
    ]
}

fn resource(name: &str, files: &[(&str, &str)]) -> CachedResource {
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: String::new(),
        },
        files: files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
            .collect(),
    }
}

/// What `files` print when they start as a resource, or why they do not start.
fn start(files: &[(&str, &str)]) -> Result<Vec<String>, String> {
    let mut runtime = Runtime::new();
    let started = runtime.start(&resource("hud", files));
    started.map_err(|error| romevi_script::describe_failure("hud", &error))?;
    let printed = runtime.drain().into_iter();
    Ok(printed
        .filter_map(|outbound| match outbound {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect())
}

/// Every global and library member of a fresh state is on the pinned list. A Pluto that brings a
/// new one fails here until someone decides on it (`sandbox/allowed.rs`). Written again with
/// `ROMEVI_PIN_WRITE=1`.
#[test]
fn a_state_holds_the_pinned_names_and_no_others() {
    let mut names = String::new();
    for (side, globals) in [
        ("server", surface::baseline_server().unwrap()),
        ("game", surface::baseline_game().unwrap()),
    ] {
        for global in globals {
            names.push_str(&format!("{side} {}\n", global.name));
        }
    }
    if std::env::var("ROMEVI_PIN_WRITE").as_deref() == Ok("1") {
        std::fs::write(PIN, &names).unwrap();
        return;
    }
    let pinned = std::fs::read_to_string(PIN).unwrap().replace("\r\n", "\n");
    assert_eq!(names, pinned, "write {PIN} again with ROMEVI_PIN_WRITE=1");
}

#[test]
fn what_could_reach_out_is_not_there() {
    let gone = [
        "io",
        "debug",
        "package",
        "load",
        "loadfile",
        "loadstring",
        "dofile",
        "collectgarbage",
        "dumpvar",
        "exportvar",
        "wcall",
        "callonce",
        "newuserdata",
        "sdiv",
        "json",
        "crypto",
        "http",
        "socket",
        "ffi",
        "canvas",
        "scheduler",
        "wasm",
        "buffer",
        "bigint",
        "regex",
        "xml",
        "string.dump",
        "coroutine.sleep",
    ];
    let os = [
        "execute",
        "exit",
        "getenv",
        "setlocale",
        "tmpname",
        "remove",
        "rename",
        "sleep",
        "dnsresolve",
        "platform",
        "arch",
    ];
    for (side, sandbox) in states(false) {
        let is_nil = |name: &str| {
            let code = format!("return {name} == nil");
            sandbox.lua.load(code).eval::<bool>().unwrap()
        };
        for name in gone {
            assert!(is_nil(name), "{side}: {name}");
        }
        for name in os {
            assert!(
                side == "game" || is_nil(&format!("os.{name}")),
                "{side}: os.{name}"
            );
        }
        assert_eq!(is_nil("os"), side == "game");
        // Plain tables have no metatable, and the strings' is the state's own.
        assert!(is_nil("getmetatable({})"), "{side}");
        sandbox
            .lua
            .load("getmetatable('').__index.mine = 1")
            .exec()
            .unwrap();
    }
    for (_, fresh) in states(false) {
        assert!(
            fresh
                .lua
                .load("return ('').mine == nil")
                .eval::<bool>()
                .unwrap()
        );
    }
}

/// Pluto runs some calls while it compiles (`$name.call(...)`): none reads a file, the
/// environment or the network, because the libraries are not in the build.
#[test]
fn nothing_reaches_out_while_a_script_compiles() {
    let secret = std::env::temp_dir().join(format!("romevi-compile-{}.txt", std::process::id()));
    std::fs::write(&secret, "the secret text").unwrap();
    let path = secret.display().to_string().replace('\\', "/");
    for (side, sandbox) in states(false) {
        for code in [
            format!("return $io.contents('{path}')"),
            format!("$include '{path}'"),
            "return $os.getenv('PATH')".to_owned(),
            "return $crypto.joaat('x')".to_owned(),
            "return $http.request('http://127.0.0.1/')".to_owned(),
            "return $socket.connect('127.0.0.1', 1)".to_owned(),
            "return $ffi.open('x')".to_owned(),
        ] {
            let error = sandbox
                .lua
                .load(&code)
                .into_function()
                .unwrap_err()
                .to_string();
            assert!(
                !error.contains("the secret text"),
                "{side}: {code}: {error}"
            );
        }
    }
    std::fs::remove_file(&secret).unwrap();
}

#[test]
fn compiled_code_is_refused_whatever_its_header() {
    let headers: [&[u8]; 4] = [
        b"\x1bLua\x54\x00\x19\x93\r\n\x1a\n",
        b"\x1bLua\x55\x00\x19\x93\r\n\x1a\n",
        b"\x1bLua\x55P\x19\x93\r\n\x1a\n",
        b"\x1bPluto",
    ];
    for (side, sandbox) in states(false) {
        let made = sandbox
            .lua
            .load("local t = ... return 1 in t")
            .into_function();
        let dumped = made.unwrap().dump(false);
        for bytes in headers.into_iter().chain([dumped.as_slice()]) {
            assert!(sandbox.exec(bytes, "@hud/server.lua").is_err(), "{side}");
        }
    }
}

#[test]
fn a_library_outside_the_resource_is_not_required() {
    for name in ["pluto:json", "crypto", "io", "secret", "../main"] {
        let script = format!("require('{name}')");
        let error = start(&[
            ("manifest.toml", "scripts = ['main.lua']"),
            ("main.lua", &script),
        ])
        .unwrap_err();
        assert!(
            error.contains("declared resource scripts"),
            "{name}: {error}"
        );
    }
}

#[test]
fn a_resource_starts_and_requires_without_the_extension() {
    let printed = start(&[
        (
            "manifest.toml",
            "scripts = ['lib/util.lua', 'old/help.lua', 'main.lua']",
        ),
        ("lib/util.lua", "return { twice = |x| -> x * 2 }"),
        ("old/help.lua", "return 'help'"),
        (
            "main.lua",
            "print(require('lib.util').twice(4), require('old.help'), require('old/help.lua'))",
        ),
    ]);
    assert_eq!(printed.unwrap(), ["8 help help"]);
}

#[test]
fn the_extension_that_is_not_read_is_refused_with_what_to_rename() {
    for name in ["manifest.pluto", "manifest.lua"] {
        let manifest = start(&[(name, "script 'server.lua'")]).unwrap_err();
        let expected = format!("has a {name}, which is not read: write it as manifest.toml");
        assert!(manifest.contains(&expected), "{manifest}");
    }
    for (list, name) in [("scripts", "main"), ("maps", "maps/a"), ("files", "data")] {
        let listed = format!("{list} = ['{name}.pluto']");
        let error = start(&[("manifest.toml", &listed)]).unwrap_err();
        let expected = format!(
            "in `{list}`, `{name}.pluto` ends in .pluto, which is not read: rename the file to `{name}.lua`"
        );
        assert!(error.contains(&expected), "{error}");
    }
    // The one that is read is used, and the server warns of the other.
    let both = [
        ("manifest.pluto", "scripts = ['gone.lua']"),
        ("manifest.toml", "scripts = ['main.lua']"),
        ("main.lua", "print(1)"),
    ];
    assert_eq!(start(&both).unwrap(), ["1"]);
    // The same file listed twice is one file.
    let twice = "scripts = ['main.lua', 'main.lua']";
    let twice = start(&[("manifest.toml", twice), ("main.lua", "print(1)")]);
    assert_eq!(twice.unwrap(), ["1"]);
    let none = start(&[("main.lua", "")]).unwrap_err();
    assert!(none.contains("no manifest.toml"), "{none}");
}

#[test]
fn compatible_mode_makes_the_keywords_names_in_every_script() {
    let script = "class = 'a' new = function(x) return x end print(new(class))";
    let files = |manifest: &'static str| [("manifest.toml", manifest), ("server.lua", script)];
    let on = start(&files("compatible_mode = true\nscripts = ['server.lua']")).unwrap();
    assert_eq!(on, ["a"]);
    // Without it, a file that only reads such a global does not compile, and is told why.
    let reads = start(&[
        ("manifest.toml", "scripts = ['server.lua']"),
        ("server.lua", "return new(1)"),
    ])
    .unwrap_err();
    assert!(reads.contains("compatible_mode = true"), "{reads}");
    // One that declares it compiles, and is warned once.
    let warned = start(&[
        ("manifest.toml", "scripts = ['server.lua']"),
        (
            "server.lua",
            "local class = 1\nlocal function f(class) return class end",
        ),
    ])
    .unwrap();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(
        warned[0].starts_with("warning: server.lua:1: 'class'"),
        "{warned:?}"
    );
}

/// A state is made on one thread and runs on another.
#[test]
fn a_state_moves_between_threads() {
    fn moves<T: Send>(_: &T) {}
    let [(_, server), (_, game)] = states(false);
    moves(&Runtime::new());
    moves(&game);
    let ran = std::thread::spawn(move || server.lua.load("return 1 + 1").eval::<i64>().unwrap());
    assert_eq!(ran.join().unwrap(), 2);
}

/// The warnings a resource shows while it starts are counted, for the server's start line.
#[test]
fn the_warnings_of_a_start_are_counted() {
    let mut runtime = Runtime::new();
    let script = "local class = 1\nwarn('mine')\nprint(class)";
    let files = [
        ("manifest.toml", "scripts = ['main.lua']"),
        ("main.lua", script),
    ];
    runtime.start(&resource("noisy", &files)).unwrap();
    let files = [
        ("manifest.toml", "scripts = ['main.lua']"),
        ("main.lua", "print(1)"),
    ];
    runtime.start(&resource("quiet", &files)).unwrap();
    assert_eq!(
        (runtime.warnings("noisy"), runtime.warnings("quiet")),
        (2, 0)
    );
    assert_eq!(runtime.warnings("nobody"), 0);
}
