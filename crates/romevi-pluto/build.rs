// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Builds Pluto from the vendored sources (`pluto/`, which stay as upstream has them; the patches
//! of `patches/` are applied to copies here) with the shim (`shim/`), and
//! links it for mlua, whose `external` feature leaves compiling and linking the interpreter to
//! this crate. Two static libraries: `soup` (the few files of Pluto's support library the kept
//! files need) and `pluto` (the language, the kept libraries, the shim).
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Pluto's files that are never compiled: the program entries, the library opener, and every
/// library a sandbox must not hold (the shim stands in for each).
const LEFT_OUT: &[&str] = &[
    "lua.cpp",
    "luac.cpp",
    "linit.cpp",
    "liolib.cpp",
    "loadlib.cpp",
    "ldblib.cpp",
    "lhttplib.cpp",
    "lsocketlib.cpp",
    "lffi.cpp",
    "lcanvas.cpp",
    "lschedulerlib.cpp",
    "lwasmlib.cpp",
    "lcryptolib.cpp",
    "ljson.cpp",
    "lbase32.cpp",
    "lbase58.cpp",
    "lbase64.cpp",
    "lassertlib.cpp",
    "lvector3lib.cpp",
    "lurllib.cpp",
    "lstarlib.cpp",
    "lcatlib.cpp",
    "lbigint.cpp",
    "lxml.cpp",
    "lregex.cpp",
    "lbufferlib.cpp",
];

/// Soup's files that are never compiled: its OS and network layer, whose strings are seeded
/// from `__TIME__` (they do not compile under a reproducible build, and a build seeded by the
/// clock is not reproducible), and the system's DNS resolver. The shim defines the four
/// functions of theirs the kept files name.
const SOUP_LEFT_OUT: &[&str] = &[
    "os.cpp",
    "base.cpp",
    "Scheduler.cpp",
    "DetachedScheduler.cpp",
    "Task.cpp",
    "Socket.cpp",
    "SocketTlsHandshaker.cpp",
    "HttpRequest.cpp",
    "HttpRequestTask.cpp",
    "MimeMessage.cpp",
    "netConnectTask.cpp",
    "dnsResolver.cpp",
    "dnsHttpResolver.cpp",
    "dnsSmartResolver.cpp",
    "Bigint.cpp",
    "ecc.cpp",
    "rsa.cpp",
    "dnsOsResolver.cpp",
];

/// Defined for every Pluto file, each with its reason.
const DEFINES: &[&str] = &[
    // Errors and yields jump (setjmp/longjmp), as mlua's own error handling expects, and cost a
    // jump instead of a C++ throw. No reachable function holds a C++ object when it raises.
    "LUA_USE_LONGJMP",
    // No `io`, no `os.remove`/`os.rename`, `$include` is an error.
    "PLUTO_NO_FILESYSTEM",
    // No `os.execute`, no `io.popen`.
    "PLUTO_NO_OS_EXECUTE",
    // No C modules through `require`.
    "PLUTO_NO_BINARIES",
    // Only for the day `ldblib.cpp` is compiled by mistake.
    "PLUTO_SAFE_DEBUG_LIB",
    // Only for the day `lhttplib.cpp` is compiled by mistake.
    "PLUTO_DISABLE_HTTP_COMPLETELY",
    // The loader refuses bytecode even if a caller forgets text mode.
    "PLUTO_DISABLE_COMPILED",
    // `load` and `loadstring` of the base library refuse at the source.
    "PLUTO_DISABLE_UNMODERATED_LOAD",
    // Plain tables have no metatable: `getmetatable({}) == nil`, and mlua's raw fast path stays.
    "PLUTO_NO_DEFAULT_TABLE_METATABLE",
    // One-line errors in Lua's shape, which the runtime's failure reader reads.
    "PLUTO_SHORT_ERRORS",
    // Off upstream: the warning for one of Pluto's keywords used as a name, which authors see.
    "PLUTO_WARN_NON_PORTABLE_NAME",
    // On upstream: plain Lua shadows locals and leaves some unused; a script turns them on.
    "PLUTO_NO_WARN_VAR_SHADOW",
    "PLUTO_NO_WARN_UNUSED",
];

/// The folder of the vendored sources, of Soup's sources in it, and of the shim.
const SOURCES: &str = "pluto";
const SOUP: &str = "pluto/vendor/Soup/soup";
const SHIM: &str = "shim/romevi_pluto.cpp";
/// ROME VI's changes to files of `SOURCES`, each the patch of one file: the file, the patch.
const PATCHES: &[(&str, &str)] = &[("lvm.cpp", "patches/in-operator.patch")];

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let target = env::var("TARGET").expect("cargo sets it");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    let base = compiler(&target);

    let mut soup = base.clone();
    soup.files(sources(&manifest.join(SOUP), SOUP_LEFT_OUT));
    soup.out_dir(&out).compile("soup");

    let mut pluto = base.clone();
    for define in DEFINES {
        pluto.define(define, None);
    }
    if target.contains("windows") {
        pluto.define("LUA_USE_WINDOWS", None);
    } else if target.contains("linux") {
        pluto.define("LUA_USE_LINUX", None);
    }
    let patched: Vec<&str> = PATCHES.iter().map(|(file, _)| *file).collect();
    pluto
        .include(manifest.join(SOURCES))
        .files(sources(
            &manifest.join(SOURCES),
            &[LEFT_OUT, &patched].concat(),
        ))
        .files(
            PATCHES
                .iter()
                .map(|patch| patched_copy(&manifest, &out, patch)),
        )
        .file(manifest.join(SHIM));
    pluto.out_dir(&out).compile("pluto");

    println!("cargo:rustc-link-search=native={}", out.display());
    // Whole: mlua-sys's objects, which name `lua_*`, may come after this crate on the line.
    println!("cargo:rustc-link-lib=static:+whole-archive=pluto");
    println!("cargo:rustc-link-lib=static=soup");
    if let Some(library) = cpp_library(&target, &base) {
        println!("cargo:rustc-link-lib={library}");
    }
    for path in [SOURCES, "patches", "shim", "build.rs"] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=CXXSTDLIB");
}

/// The C++ compiler, set as Pluto's own build sets it: C++20 on MSVC (Soup needs it there),
/// C++17 elsewhere; this crate prints the link lines itself.
fn compiler(target: &str) -> cc::Build {
    let mut build = cc::Build::new();
    build.cpp(true).warnings(false).cargo_metadata(false);
    if target.contains("msvc") {
        // Unwinding for C++ frames, passed here rather than left to cc's defaults: a second net
        // under longjmp, nothing relies on it.
        build.std("c++20").flag("/EHsc").flag("/utf-8");
    } else {
        build.std("c++17").flag("-fvisibility=hidden");
    }
    if env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_none() {
        build.define("NDEBUG", None);
    }
    build
}

/// Every `.cpp` file of `folder` but those named in `left_out`, sorted, so the build is the same
/// on every machine.
fn sources(folder: &Path, left_out: &[&str]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.expect("a readable folder").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "cpp"))
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            !left_out.contains(&name)
        })
        .collect();
    files.sort();
    files
}

/// A copy of `file` with `patch` applied, in `out`. The patch must fit exactly, line for line at
/// the lines it names: after an update of the sources that moved them, the build stops here.
fn patched_copy(manifest: &Path, out: &Path, (file, patch): &(&str, &str)) -> PathBuf {
    let read = |path: PathBuf| {
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    };
    let source = read(manifest.join(SOURCES).join(file));
    let text = read(manifest.join(patch));
    let applied = apply(&source, &text)
        .unwrap_or_else(|why| panic!("{patch} does not apply to {file}: {why}"));
    let folder = out.join("patched");
    fs::create_dir_all(&folder).expect("a folder in OUT_DIR");
    let copy = folder.join(file);
    fs::write(&copy, applied).unwrap_or_else(|error| panic!("{}: {error}", copy.display()));
    copy
}

/// `source` with the hunks of a unified diff applied, or why one does not fit.
fn apply(source: &str, patch: &str) -> Result<String, String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let (mut next, mut hunks) = (0, 0);
    for line in patch.lines().skip_while(|line| !line.starts_with("@@")) {
        if let Some(header) = line.strip_prefix("@@ -") {
            let start: usize = header
                .split([',', ' '])
                .next()
                .and_then(|number| number.parse().ok())
                .ok_or("a hunk without its line")?;
            let start = start - 1;
            if start < next || start > lines.len() {
                return Err(format!("no line {} for a hunk", start + 1));
            }
            out.extend(&lines[next..start]);
            (next, hunks) = (start, hunks + 1);
            continue;
        }
        let (kind, text) = line.split_at_checked(1).unwrap_or((" ", ""));
        match kind {
            "+" => out.push(text),
            " " | "-" => {
                let there = lines.get(next).copied();
                if there != Some(text) {
                    return Err(format!("line {} is {there:?}, not {text:?}", next + 1));
                }
                if kind == " " {
                    out.push(text);
                }
                next += 1;
            }
            other => return Err(format!("a line that starts with {other:?}")),
        }
    }
    if hunks == 0 {
        return Err("it has no hunk".to_owned());
    }
    out.extend(&lines[next..]);
    Ok(out.join("\n") + "\n")
}

/// The C++ standard library to link: none on MSVC (the compiler names it), `c++` with zig and
/// on the systems whose compiler is clang's, else GCC's `stdc++`. `CXXSTDLIB` overrides it, as
/// it does for cc.
fn cpp_library(target: &str, build: &cc::Build) -> Option<String> {
    if let Ok(library) = env::var("CXXSTDLIB") {
        return (!library.is_empty()).then_some(library);
    }
    if target.contains("msvc") {
        return None;
    }
    let compiler = build.get_compiler();
    let path = compiler.path().to_string_lossy().to_lowercase();
    let clang_systems = ["apple", "freebsd", "openbsd"];
    if path.contains("zig") || clang_systems.iter().any(|system| target.contains(system)) {
        Some("c++".to_owned())
    } else {
        Some("stdc++".to_owned())
    }
}
