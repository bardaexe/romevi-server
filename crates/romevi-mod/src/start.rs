// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The start in the game's process: `DllMain` makes one thread, and the thread does the rest.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use romevi_abi::runtimes;

use crate::package::Package;
use crate::{hold, home, join, log, manifest, os, package, update};

/// DLL_PROCESS_ATTACH
const LOADED: u32 = 1;

/// The framework's entry: hosts itself in this process, told what it finds ([`TITLE_HELD`]). 0: it does.
type SelfHost = unsafe extern "C" fn(u32) -> i32;
/// The framework hears whether the version's other files are as signed (1) or not (0).
type FilesChecked = unsafe extern "C" fn(u32);
/// The framework hears of a file outside the game's process that is signed: its path (so many UTF-16
/// units) and its SHA-256 in hex (64 characters). It checks one against that before it starts it.
type SignedFile = unsafe extern "C" fn(*const u16, usize, *const u8);
/// The title is mapped and its thread waits at its entry point.
const TITLE_HELD: u32 = 1;
const SELF_HOST: &std::ffi::CStr = c"romevi_selfhost_v1";
const FILES_CHECKED: &std::ffi::CStr = c"romevi_selfhost_files_v1";
const SIGNED_FILE: &std::ffi::CStr = c"romevi_selfhost_signed_v1";
/// The characters of a SHA-256 in hex.
const SHA256_HEX: usize = 64;
/// What the framework reads: where it is, and ROME VI's home for its log and its settings.
const FRAMEWORK_VARIABLE: &str = "ROMEVI_CLIENT_DLL";
const FRAMEWORK_HOME_VARIABLE: &str = "ROMEVI_HOME";
/// The framework's folder in the home: it stays when a version goes.
const FRAMEWORK_HOME: &str = "data";

/// Windows' call when this DLL is loaded, under the loader's lock.
///
/// # Safety
/// Called by Windows alone.
#[unsafe(no_mangle)]
unsafe extern "system" fn DllMain(module: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason == LOADED {
        // SAFETY: this DLL's own handle.
        unsafe { os::no_thread_calls(module) };
        os::stay_loaded();
        let held = std::panic::catch_unwind(hold::hold).unwrap_or(false);
        // Whatever happens the runtime hears that the mod loaded: the game runs either way.
        let started = std::thread::Builder::new()
            .name("romevi-mod".into())
            .spawn(move || {
                let ran = std::panic::catch_unwind(|| run(held));
                let ran = ran.unwrap_or(Err("it failed".into()));
                if let Err(why) = &ran {
                    log::line(&format!("ROME VI stays off in this game: {why}"));
                }
                if !matches!(ran, Ok(true)) && join::asked() {
                    join::close_instead(ran.is_ok());
                }
                hold::release();
            });
        if started.is_err() {
            hold::release();
        }
    }
    1
}

/// Whether ROME VI is in the game; not when no complete version is there.
fn run(held: bool) -> Result<bool, String> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let home = home::home(folder(home::HOME_VARIABLE), folder("LOCALAPPDATA"))
        .ok_or("this Windows user has no folder for programs' data")?;
    log::start(&home);
    let runtime = runtimes::identify(os::program()).map_err(|why| why.words().to_owned())?;
    // A game runtime's first start with this DLL: ROME VI goes here.
    let _ = std::fs::create_dir_all(&home);
    log::start(&home);
    log::line(&format!(
        "game runtime: build {}, {} {}",
        runtime.build,
        if runtime.known {
            "known as"
        } else {
            "not known, taken as"
        },
        runtime.name()
    ));
    let versions = home::versions(&home);
    let (found, passed) = package::newest(&versions, &manifest::keys());
    for (version, why) in passed {
        log::line(&format!("version {version} is passed over: {why}"));
    }
    let Some(package) = found else {
        log::line(&format!(
            "ROME VI stays off in this game: no complete version in {}",
            home.display()
        ));
        // Whatever is downloaded now comes too late for a join.
        if join::asked() {
            return Ok(false);
        }
        // The title waits for nothing that takes long.
        hold::release();
        update::without_a_version(&home, &versions);
        return Ok(false);
    };
    let data = home.join(FRAMEWORK_HOME);
    std::fs::create_dir_all(&data).map_err(|error| error.to_string())?;
    // SAFETY: Windows' own call, which other threads may make at the same time.
    unsafe {
        std::env::set_var(FRAMEWORK_VARIABLE, &package.framework);
        std::env::set_var(FRAMEWORK_HOME_VARIABLE, &data);
    }
    host(&package, held)?;
    update::beside(&home, &package);
    Ok(true)
}

/// Load the framework and let it host itself, then check what it starts later.
fn host(package: &Package, held: bool) -> Result<(), String> {
    let framework = os::Dll::load(&package.framework).map_err(|error| error.to_string())?;
    let start = framework
        .export(SELF_HOST)
        .ok_or("its framework cannot host itself")?;
    // SAFETY: the framework's export of that signature.
    let start: SelfHost = unsafe { std::mem::transmute(start) };
    tell_signed_files(&framework, package);
    if held {
        log::line("the title was mapped before this mod was loaded: it waits for ROME VI");
        hold::wait_for_the_title();
    }
    // SAFETY: called once, on a thread of its own, outside the loader's lock.
    let started = unsafe { start(if held { TITLE_HELD } else { 0 }) };
    // What follows is not the title's to wait for.
    hold::release();
    match started {
        0 => log::line(&format!("ROME VI {} is in the game", package.version)),
        code => return Err(format!("its framework did not start ({code})")),
    }
    let wrong = package.wrong();
    if let Some(path) = wrong {
        log::line(&format!(
            "{} is missing or is not ROME VI's: nothing outside the game is started",
            path.display()
        ));
    }
    if let Some(told) = framework.export(FILES_CHECKED) {
        // SAFETY: the framework's export of that signature.
        let told: FilesChecked = unsafe { std::mem::transmute(told) };
        // SAFETY: as above.
        unsafe { told(u32::from(wrong.is_none())) };
    }
    Ok(())
}

/// Tell the framework which files outside the game's process are signed. An older one does not ask.
fn tell_signed_files(framework: &os::Dll, package: &Package) {
    let Some(told) = framework.export(SIGNED_FILE) else {
        return;
    };
    // SAFETY: the framework's export of that signature.
    let told: SignedFile = unsafe { std::mem::transmute(told) };
    for (path, sha256) in &package.rest {
        if sha256.len() != SHA256_HEX {
            continue;
        }
        let path: Vec<u16> = path.as_os_str().encode_wide().collect();
        // SAFETY: both live through the call, with the lengths said.
        unsafe { told(path.as_ptr(), path.len(), sha256.as_ptr()) };
    }
}
