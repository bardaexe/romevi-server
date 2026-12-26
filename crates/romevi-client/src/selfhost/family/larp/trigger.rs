// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Finding the title and the moment to attach:
//!
//! 1. The game executable (after the runtime's word for a game run on its command line) is read for
//!    its BLAKE3, its entry point and its input import (`title.rs`), on a thread of its own that needs
//!    nothing of the loader's.
//! 2. Windows tells the framework of every DLL loaded from now on (`LdrRegisterDllNotification`).
//! 3. When the runtime maps the prepared copy (`title::supported_name`), the framework checks it is
//!    that executable's and places a one-shot detour on its entry point.
//! 4. The runtime binds the copy, patches it and runs its entry point on the title's thread: the
//!    detour fires there once, after all of the runtime's own patching and before any game code, and
//!    the framework attaches (`attach.rs`).
//!
//! If the detour has not fired a minute after the copy was mapped, `framework.log` says so. Where it is
//! certain that it never will, a game started to join a server closes (`selfhost/unjoined.rs`).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use romevi_game::callhook::{OneShot, Regs};

use super::title::{self, Original};
use crate::platform::host;
use crate::selfhost::family::Title;
use crate::selfhost::os;
use crate::selfhost::pe::Pe;
use crate::selfhost::unjoined;

static FIRED: AtomicBool = AtomicBool::new(false);
/// No detour could be placed: ROME VI does not start in this game.
static FAILED: AtomicBool = AtomicBool::new(false);
/// The title was seen mapped: by the loader's word or by looking.
static MAPPED: AtomicBool = AtomicBool::new(false);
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

/// Watch for the title from now on. An error: it was mapped already, or cannot be watched for.
/// `held`: it is mapped, and its thread waits at its entry point (`romevi-mod`, `hold.rs`).
pub(super) fn watch_for_the_title(held: bool) -> Result<(), String> {
    read_the_executable()?;
    watch_the_loader()?;
    mapped_already(held)?;
    std::thread::Builder::new()
        .name("romevi-watch".into())
        .spawn(watch)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The title may be mapped already, when this DLL took long to load (a first start after an update,
/// read from the disk and looked at by an antivirus program). The runtime still has its imports to
/// bind before it runs the title, so the detour is placed all the same, unless the title's thread is
/// there and not held.
fn mapped_already(held: bool) -> Result<(), String> {
    let runtime = host::runtime();
    let modules = os::loaded_modules();
    let Some(path) = modules.iter().find(|path| title::is_title(runtime, path)) else {
        return Ok(());
    };
    if !held && os::has_thread(&runtime.title_thread) != Some(false) {
        return Err(format!(
            "the game was started before ROME VI was ready ({path}); the next start is quicker"
        ));
    }
    // SAFETY: a NUL-terminated path; the module stays loaded while the game runs.
    let base = unsafe { os::GetModuleHandleW(os::wide(path).as_ptr()) } as usize;
    let mapped = Pe::parse(&os::Memory(base), false).ok_or("the mapped title has no headers")?;
    tracing::info!("the title was mapped before the framework was ready");
    title_mapped(path, base, mapped.size_of_image as usize);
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
    let path = title::game_exe(host::runtime(), &arguments)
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
        if FAILED.load(Ordering::Acquire) {
            unjoined::close_instead(unjoined::Why::NotStarted);
            return;
        }
        let mapped = *MAPPED_AT.lock().unwrap_or_else(|e| e.into_inner());
        if mapped.is_none_or(|at| at.elapsed() <= FIRES_WITHIN) {
            continue;
        }
        // SAFETY: the title stays mapped while the game runs.
        let armed = SHOT.get().map(|shot| unsafe { shot.armed() });
        let why = match armed {
            // A busy PC: ROME VI starts with the title, whenever that is.
            Some(true) => {
                tracing::warn!(
                    "the title was mapped a minute ago and has not started yet; ROME VI starts with it"
                );
                return;
            }
            Some(false) => "something wrote over the detour",
            None => "no detour was placed; see above",
        };
        tracing::error!(
            "ROME VI's trigger never fired: the title was mapped a minute ago and its entry point \
             has not run through the detour ({why}). ROME VI stays off in this game."
        );
        // Only once the title runs is it certain that it went past ROME VI.
        while os::has_thread(&host::runtime().title_thread) != Some(true) {
            std::thread::sleep(WATCH_EVERY);
        }
        if !FIRED.load(Ordering::Acquire) {
            unjoined::close_instead(unjoined::Why::InTheWay);
        }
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
        if !title::is_title(host::runtime(), &name) {
            return;
        }
        title_mapped(&name, data.base as usize, data.size as usize);
    });
}

/// The title's copy is mapped, and has not run: place the detour, once.
fn title_mapped(name: &str, base: usize, size: usize) {
    if MAPPED.swap(true, Ordering::AcqRel) {
        return;
    }
    *MAPPED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    match prepare(base, size) {
        Ok(entry) => {
            tracing::info!("title {name} mapped at {base:#x}: entry detour placed at {entry:#x}")
        }
        Err(error) => {
            tracing::error!("title {name} mapped, but ROME VI does not attach: {error}");
            FAILED.store(true, Ordering::Release);
        }
    }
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
    // SAFETY: the title's entry point, mapped and not yet run (the runtime runs it on its
    // own thread after binding); `fired` undoes the detour first.
    let shot = unsafe { OneShot::place(entry, fired) }.map_err(|e| e.to_string())?;
    let _ = SHOT.set(shot);
    let _ = TITLE.set(Title {
        base,
        size,
        blake3: original.blake3,
        input: original.gameinput,
    });
    Ok(entry)
}

/// The detour: on the title's thread, once, before the title's first instruction.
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
        tracing::error!("ROME VI's self-hosted attach panicked");
        unjoined::close_instead(unjoined::Why::NotStarted);
    }
}

fn attach() {
    let Some(title) = TITLE.get() else { return };
    let thread = os::thread_description();
    tracing::info!(
        "entry detour fired on thread {:?}, before the title's first instruction",
        thread.as_deref().unwrap_or("?")
    );
    let expected = &host::runtime().title_thread;
    if thread.as_deref().is_some_and(|name| name != expected) {
        tracing::warn!(
            "the entry ran on a thread not named {expected}: the runtime changed its start"
        );
    }
    crate::selfhost::attach::attach(title);
}
