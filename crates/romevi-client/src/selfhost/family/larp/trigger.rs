// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The self-hosted start. The mod's first DLL (`crates/romevi-mod`), which the runtime loads before
//! the title, loads this DLL from a thread of its own and calls [`romevi_selfhost_v1`]. From there:
//!
//! 1. The game executable (`run <exe>` on the runtime's command line) is read for its BLAKE3, its
//!    entry point and its input import (`title.rs`), on a thread of its own that needs nothing of
//!    the loader's.
//! 2. Windows tells the framework of every DLL loaded from now on (`LdrRegisterDllNotification`).
//! 3. DXGI's swap chain creation and the program's input imports are watched (`present.rs`,
//!    `window.rs`): both do nothing until something of ROME VI's shows.
//! 4. When the runtime maps the prepared copy (`title::supported_name`), the framework
//!    checks it is that executable's and places a one-shot detour on its entry point.
//! 5. The runtime binds the copy, patches it and runs its entry point on `title-main`: the detour
//!    fires there once, after all of the runtime's own patching and before any game code, and the
//!    framework attaches (`attach.rs`).
//!
//! If the detour has not fired a minute after the copy was mapped, `framework.log` says so.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use romevi_abi::runtimes;
use romevi_game::callhook::{OneShot, Regs};

use super::title::{self, Original};
use crate::platform::host;
use crate::selfhost::os;
use crate::selfhost::pe::Pe;

static STARTED: AtomicBool = AtomicBool::new(false);
static FIRED: AtomicBool = AtomicBool::new(false);
static ORIGINAL: Mutex<Option<Result<Original, String>>> = Mutex::new(None);
static READ: Condvar = Condvar::new();
static TITLE: OnceLock<Title> = OnceLock::new();
static SHOT: OnceLock<OneShot> = OnceLock::new();
static MAPPED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// How long the loader waits for the executable to be read, at most: the reader runs already, and
/// takes a moment.
const READ_LIMIT: Duration = Duration::from_secs(5);
/// How often the watch looks, and how long after the mapping the detour should have fired.
const WATCH_EVERY: Duration = Duration::from_secs(1);
const FIRES_WITHIN: Duration = Duration::from_secs(60);
/// The thread this family of runtimes starts the title on.
const TITLE_THREAD: &str = "title-main";
/// The export's answers.
const STARTS: i32 = 0;
const REFUSED: i32 = -1;

/// The title the runtime mapped, checked.
#[derive(Debug)]
pub(in crate::selfhost) struct Title {
    pub(in crate::selfhost) base: usize,
    pub(in crate::selfhost) size: usize,
    pub(in crate::selfhost) original: Original,
}

/// Called once by the mod's first DLL, from its own thread (never under the loader's lock). 0: the
/// framework hosts itself.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_selfhost_v1(_reserved: u32) -> i32 {
    match std::panic::catch_unwind(start) {
        Ok(Ok(())) => STARTS,
        Ok(Err(error)) => {
            tracing::error!("ROME VI does not host itself in this game: {error}");
            REFUSED
        }
        Err(_) => REFUSED,
    }
}

/// The mod's first DLL checked the version's other files: 1, all are as signed. Until then the
/// framework starts none of its programs.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_selfhost_files_v1(signed: u32) {
    host::programs_checked(signed == 1);
    if signed != 1 {
        tracing::error!("ROME VI's programs are not as signed: none is started");
    }
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    capacity: u16,
    buffer: *const u16,
}

#[repr(C)]
struct Loaded {
    flags: u32,
    full_name: *const UnicodeString,
    base_name: *const UnicodeString,
    base: *mut c_void,
    size: u32,
}

type Notification = unsafe extern "system" fn(u32, *const Loaded, *mut c_void);

/// `ntdll!LdrRegisterDllNotification`: documented, but in no import library, so found at run time.
type Register = unsafe extern "system" fn(u32, Notification, *mut c_void, *mut *mut c_void) -> i32;

fn start() -> Result<(), String> {
    if STARTED.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    if let Some(home) = crate::platform::settings::home() {
        crate::platform::log::init(&home);
    }
    let runtime = runtimes::identify(os::program()).map_err(|why| why.words().to_owned())?;
    tracing::info!(
        "ROME VI hosts itself in {} (build {}, {}); the title {} is expected",
        runtime.name(),
        runtime.build,
        if runtime.known {
            "in the table"
        } else {
            "not in the table: taken as the newest known"
        },
        title::supported_name(runtime.release.family)
    );
    host::hosts_itself_in(runtime);
    read_the_executable()?;
    watch_the_loader()?;
    if let Some(path) = os::loaded_modules()
        .iter()
        .find(|p| title::is_title(host::family(), p))
    {
        // Mapped before the framework could watch: its entry point may already be running.
        return Err(format!(
            "the title ({path}) was mapped before the framework started"
        ));
    }
    crate::selfhost::present::install();
    crate::selfhost::window::install_imports();
    std::thread::Builder::new()
        .name("romevi-watch".into())
        .spawn(watch)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Hear of every DLL loaded from now on ([`loaded`]).
fn watch_the_loader() -> Result<(), String> {
    let register = os::export("ntdll.dll", c"LdrRegisterDllNotification")
        .ok_or("the loader's DLL notifications are not offered")?;
    // SAFETY: ntdll's function of that signature.
    let register: Register = unsafe { std::mem::transmute(register) };
    let mut cookie = std::ptr::null_mut();
    // SAFETY: a static function that lives as long as the process; the cookie is ours.
    let status = unsafe { register(0, loaded, std::ptr::null_mut(), &mut cookie) };
    if status < 0 {
        return Err(format!("DLL notifications refused ({status:#x})"));
    }
    Ok(())
}

/// Read the game executable on a thread of its own, which runs when this returns: a thread's start
/// needs the loader, and the loader may wait for what this one reads ([`prepare`]). It calls nothing
/// that needs the loader.
fn read_the_executable() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().collect();
    let path = title::game_exe(host::family(), &arguments)
        .ok_or_else(|| title::Error::NoPath.to_string())?;
    let (runs, running) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("romevi-read".into())
        .spawn(move || {
            let _ = runs.send(());
            let started = Instant::now();
            let original =
                title::read_original(&path).map_err(|error| format!("{}: {error}", path.display()));
            let told = original.clone();
            *ORIGINAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(original);
            READ.notify_all();
            tell_what_was_read(told, started.elapsed());
        })
        .map_err(|error| error.to_string())?;
    running
        .recv()
        .map_err(|_| "the game executable is not read".to_owned())
}

fn tell_what_was_read(original: Result<Original, String>, took: Duration) {
    match original {
        Ok(original) => tracing::info!(
            "game executable read in {} ms: entry {:#x}, {} bytes mapped, input import {}",
            took.as_millis(),
            original.entry,
            original.size_of_image,
            original
                .gameinput
                .map_or("not found".to_string(), |slot| format!("at {slot:#x}")),
        ),
        Err(error) => tracing::error!("ROME VI cannot check the game: {error}"),
    }
}

/// Say so when the copy was mapped and the detour never fired.
fn watch() {
    loop {
        std::thread::sleep(WATCH_EVERY);
        if FIRED.load(Ordering::Acquire) {
            return;
        }
        let mapped = *MAPPED_AT.lock().unwrap_or_else(|e| e.into_inner());
        if mapped.is_none_or(|at| at.elapsed() <= FIRES_WITHIN) {
            continue;
        }
        // SAFETY: the title stays mapped while the game runs.
        let armed = SHOT.get().map(|shot| unsafe { shot.armed() });
        tracing::error!(
            "ROME VI's trigger never fired: the title was mapped a minute ago and its entry point \
             has not run through the detour ({}). ROME VI stays off in this game.",
            match armed {
                Some(true) => "the detour is still in place: the title has not started",
                Some(false) => "something wrote over the detour",
                None => "no detour was placed; see above",
            }
        );
        return;
    }
}

fn wide_string(string: *const UnicodeString) -> Option<String> {
    if string.is_null() {
        return None;
    }
    // SAFETY: the loader's string, valid for the notification.
    let string = unsafe { &*string };
    if string.buffer.is_null() {
        return None;
    }
    // SAFETY: `length` bytes of UTF-16 at `buffer`.
    let units =
        unsafe { std::slice::from_raw_parts(string.buffer, usize::from(string.length) / 2) };
    Some(String::from_utf16_lossy(units))
}

/// A DLL was mapped (under the loader lock, on the thread that loads it).
unsafe extern "system" fn loaded(reason: u32, data: *const Loaded, _context: *mut c_void) {
    const LOADED: u32 = 1;
    if reason != LOADED || data.is_null() || TITLE.get().is_some() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the loader's data, valid for the notification.
        let data = unsafe { &*data };
        let Some(name) = wide_string(data.full_name).or_else(|| wide_string(data.base_name)) else {
            return;
        };
        if !title::is_title(host::family(), &name) {
            return;
        }
        *MAPPED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        match prepare(data.base as usize, data.size as usize) {
            Ok(entry) => tracing::info!(
                "title {name} mapped at {:#x}: entry detour placed at {entry:#x}",
                data.base as usize
            ),
            Err(error) => {
                tracing::error!("title {name} mapped, but ROME VI does not attach: {error}")
            }
        }
    });
}

fn prepare(base: usize, size: usize) -> Result<usize, String> {
    // The executable is read on the framework's thread.
    let guard = ORIGINAL.lock().map_err(|_| "poisoned")?;
    let (guard, _) = READ
        .wait_timeout_while(guard, READ_LIMIT, |read| read.is_none())
        .map_err(|_| "poisoned")?;
    let original = match guard.as_ref() {
        Some(Ok(original)) => original.clone(),
        Some(Err(error)) => return Err(error.clone()),
        None => return Err("the game executable was not read in time".into()),
    };
    drop(guard);
    original.supported().map_err(|e| e.to_string())?;
    let mapped = Pe::parse(&os::Memory(base), false).ok_or("the mapped title has no headers")?;
    original.matches(&mapped).map_err(|e| e.to_string())?;
    if size < original.size_of_image as usize {
        return Err("the mapped title is smaller than the executable".into());
    }
    let entry = base + original.entry as usize;
    // SAFETY: the title's entry point, mapped and not yet run (the runtime runs it on `title-main`
    // after binding); `fired` undoes the detour first.
    let shot = unsafe { OneShot::place(entry, fired) }.map_err(|e| e.to_string())?;
    let _ = SHOT.set(shot);
    let _ = TITLE.set(Title {
        base,
        size,
        original,
    });
    Ok(entry)
}

/// The detour: on `title-main`, once, before the title's first instruction.
unsafe extern "C" fn fired(_registers: *mut Regs) {
    if let Some(shot) = SHOT.get() {
        // SAFETY: the detour's routine, the only thread at the entry.
        if let Err(error) = unsafe { shot.undo() } {
            tracing::error!("the entry detour could not be undone: {error}");
        }
    }
    if FIRED.swap(true, Ordering::AcqRel) {
        return;
    }
    if std::panic::catch_unwind(attach).is_err() {
        tracing::error!("ROME VI's self-hosted attach panicked; the game goes on without it");
    }
}

fn attach() {
    let Some(title) = TITLE.get() else { return };
    let thread = os::thread_description();
    tracing::info!(
        "entry detour fired on thread {:?}, before the title's first instruction",
        thread.as_deref().unwrap_or("?")
    );
    if thread.as_deref().is_some_and(|name| name != TITLE_THREAD) {
        tracing::warn!(
            "the entry ran on a thread not named {TITLE_THREAD}: the runtime changed its start"
        );
    }
    crate::selfhost::attach::attach(title);
}
