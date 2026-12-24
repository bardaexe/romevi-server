// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Holding the title's start. Most runtimes load their mods before they map the title, and the
//! framework is ready long before the title runs. Some load them once the title is mapped and patched,
//! and start it right after: ROME VI would always come too late there. So when the title is mapped
//! already as this DLL is loaded, its entry point gets a jump to [`waits`]: the title's own thread
//! waits there until the framework has placed its detour, or [`LONGEST`] is over. Then the title's
//! bytes go back and it runs.
//!
//! The framework's detour is placed over this jump and puts it back when it is done; the thread then
//! comes here once more, finds nothing to wait for and goes on with the title's own bytes.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use romevi_abi::runtimes;

/// The title starts without ROME VI after this. A guess, far over what a first start took (four
/// seconds, read from the disk and looked at by an antivirus program).
const LONGEST: Duration = Duration::from_secs(30);
/// How long the title's thread is waited for: it comes at once.
const COMES_WITHIN: Duration = Duration::from_secs(5);

/// `jmp [rip+0]`, then the address.
const JUMP: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
const JUMP_LEN: usize = JUMP.len() + size_of::<usize>();
type Bytes = [u8; JUMP_LEN];

/// Room for a program's headers.
const HEADERS: usize = 0x1000;
const PE_HEADER_AT: usize = 0x3C;
const PE_MARK: [u8; 4] = *b"PE\0\0";
/// From the PE header.
const TIMESTAMP: usize = 0x08;
const ENTRY: usize = 0x28;
const SIZE_OF_IMAGE: usize = 0x50;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn K32EnumProcessModules(
        process: *mut c_void,
        modules: *mut *mut c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    fn VirtualProtect(at: *const c_void, size: usize, new: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, at: *const c_void, size: usize) -> i32;
}

/// The entry point held, and what was there.
struct Held {
    entry: usize,
    title: Bytes,
}

static HELD: OnceLock<Held> = OnceLock::new();

#[derive(Default)]
struct State {
    come: bool,
    released: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    come: false,
    released: false,
});
static CHANGED: Condvar = Condvar::new();

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a program's headers say of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Image {
    timestamp: u32,
    size: u32,
    entry: u32,
}

fn image(headers: &[u8]) -> Option<Image> {
    let word = |at: usize| {
        let bytes = headers.get(at..at + size_of::<u32>())?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let at = word(PE_HEADER_AT)? as usize;
    if headers.get(at..at + PE_MARK.len())? != PE_MARK {
        return None;
    }
    Some(Image {
        timestamp: word(at + TIMESTAMP)?,
        size: word(at + SIZE_OF_IMAGE)?,
        entry: word(at + ENTRY)?,
    })
}

/// The game executables a command line may name: what follows a runtime's word for running one.
fn games(arguments: &[String]) -> Vec<PathBuf> {
    arguments
        .windows(2)
        .skip(1)
        .filter(|pair| {
            let mut words = runtimes::all().iter().map(|runtime| &runtime.run);
            words.any(|word| pair[0].eq_ignore_ascii_case(word))
        })
        .map(|pair| PathBuf::from(&pair[1]))
        .collect()
}

/// Whether a loaded DLL's path is one a runtime gives the copies it maps.
fn is_a_copy(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let name = name.to_lowercase();
    runtimes::all()
        .iter()
        .any(|runtime| name.starts_with(&runtime.title_prefix))
}

/// The bases of the copies mapped now.
fn copies() -> Vec<usize> {
    const MOST: usize = 1024;
    const LONGEST_PATH: usize = 1024;
    let mut modules = vec![std::ptr::null_mut::<c_void>(); MOST];
    let mut needed = 0u32;
    // SAFETY: a list of the size said, in this process.
    let told = unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            size_of_val(modules.as_slice()) as u32,
            &mut needed,
        )
    };
    if told == 0 {
        return Vec::new();
    }
    modules.truncate(needed as usize / size_of::<*mut c_void>());
    let mut name = [0u16; LONGEST_PATH];
    modules.retain(|&module| {
        // SAFETY: a loaded module and a buffer of the size said.
        let length =
            unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
        is_a_copy(&String::from_utf16_lossy(&name[..length.min(name.len())]))
    });
    modules.into_iter().map(|module| module as usize).collect()
}

fn headers_of(path: &Path) -> Option<Image> {
    use std::io::Read;
    let mut headers = Vec::with_capacity(HEADERS);
    let file = std::fs::File::open(path).ok()?;
    file.take(HEADERS as u64).read_to_end(&mut headers).ok()?;
    image(&headers)
}

/// The entry point of the title when it is mapped already: the copy with the game executable's size
/// and link time (its own entry point is cleared).
fn mapped_title() -> Option<usize> {
    let copies = copies();
    if copies.is_empty() {
        return None;
    }
    let arguments: Vec<String> = std::env::args_os()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let game = games(&arguments).iter().find_map(|path| headers_of(path))?;
    let base = copies.into_iter().find(|&base| {
        // SAFETY: a module's first page is its headers, mapped while it is loaded.
        let mapped = image(unsafe { std::slice::from_raw_parts(base as *const u8, HEADERS) });
        mapped.is_some_and(|copy| (copy.timestamp, copy.size) == (game.timestamp, game.size))
    })?;
    (game.entry != 0 && game.entry < game.size).then_some(base + game.entry as usize)
}

/// Hold the title when it is mapped already. Called as this DLL is loaded, by the thread that starts
/// the title later: it has not run. True: it is held until [`release`].
pub fn hold() -> bool {
    mapped_title().is_some_and(|entry| {
        // SAFETY: the title's entry point, which nothing has run yet.
        unsafe { hold_at(entry) }
    })
}

/// # Safety
/// `entry` is mapped code of at least [`JUMP_LEN`] bytes that no thread runs yet.
unsafe fn hold_at(entry: usize) -> bool {
    // SAFETY: the caller's promise.
    let title: Bytes = unsafe { (entry as *const Bytes).read_unaligned() };
    HELD.set(Held { entry, title }).is_ok()
        // SAFETY: the caller's promise.
        && unsafe { write(entry, &jump()) }
}

fn jump() -> Bytes {
    let mut code = [0; JUMP_LEN];
    code[..JUMP.len()].copy_from_slice(&JUMP);
    code[JUMP.len()..].copy_from_slice(&(waits as *const () as usize).to_le_bytes());
    code
}

/// Write over code. False: Windows does not let it be written.
///
/// # Safety
/// `at` is mapped code that no thread runs now.
unsafe fn write(at: usize, code: &Bytes) -> bool {
    /// PAGE_EXECUTE_READWRITE.
    const WRITABLE: u32 = 0x40;
    let mut before = 0;
    let place = at as *const c_void;
    // SAFETY: the caller's promise; the page gets its protection back.
    unsafe {
        if VirtualProtect(place, JUMP_LEN, WRITABLE, &mut before) == 0 {
            return false;
        }
        (at as *mut Bytes).write_unaligned(*code);
        VirtualProtect(place, JUMP_LEN, before, &mut before);
        FlushInstructionCache(GetCurrentProcess(), place, JUMP_LEN);
    }
    true
}

/// Where the held entry point jumps to: waits, then runs the entry point as it was called.
#[unsafe(naked)]
unsafe extern "system" fn waits() {
    // rcx is the entry point's one argument. The push aligns the stack for the call.
    std::arch::naked_asm!(
        "push rcx",
        "sub rsp, 32",
        "call {wait}",
        "add rsp, 32",
        "pop rcx",
        "jmp rax",
        wait = sym wait,
    )
}

/// On the title's thread, at its entry point: where to go on.
extern "system" fn wait() -> usize {
    let mut now = state();
    now.come = true;
    CHANGED.notify_all();
    let _ = CHANGED.wait_timeout_while(now, LONGEST, |state| !state.released);
    // This runs only behind the jump `hold_at` wrote after it set this.
    let Some(held) = HELD.get() else {
        std::process::abort()
    };
    // SAFETY: the entry point; the thread that would run it is this one.
    unsafe {
        if (held.entry as *const Bytes).read_unaligned() == jump() {
            write(held.entry, &held.title);
        }
    }
    held.entry
}

/// Wait for the title's thread to be held, so that nothing runs the entry point while the framework
/// writes there.
pub fn wait_for_the_title() {
    let _ = CHANGED.wait_timeout_while(state(), COMES_WITHIN, |state| !state.come);
}

/// The title may start.
pub fn release() {
    state().released = true;
    CHANGED.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(at: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    }

    /// `lea eax, [rcx+1]; ret`, and what follows it.
    const TITLE: Bytes = [0x8D, 0x41, 0x01, 0xC3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    /// `mov eax, 7; ret`: what stands for the framework's detour.
    const DETOUR: [u8; 6] = [0xB8, 7, 0, 0, 0, 0xC3];

    /// The whole way of a held title: one test, since a process has one title.
    #[test]
    fn a_held_title_waits_then_runs_the_detour_and_then_itself() {
        const COMMIT_AND_RESERVE: u32 = 0x3000;
        const EXECUTE_READ_WRITE: u32 = 0x40;
        // SAFETY: a page of the test's own.
        let entry = unsafe {
            VirtualAlloc(
                std::ptr::null_mut(),
                HEADERS,
                COMMIT_AND_RESERVE,
                EXECUTE_READ_WRITE,
            )
        } as usize;
        let read = || {
            // SAFETY: the page above.
            unsafe { (entry as *const Bytes).read_unaligned() }
        };
        // SAFETY: the page above, which nothing runs.
        unsafe {
            assert!(write(entry, &TITLE));
            assert!(hold_at(entry));
        }
        // SAFETY: the page holds a function of this kind, whatever is written there.
        let run: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(entry) };
        let title = std::thread::spawn(move || run(41));
        wait_for_the_title();
        assert!(state().come && !title.is_finished());
        // The framework's detour goes over the jump, and keeps what it found.
        let found = read();
        let mut detoured = found;
        detoured[..DETOUR.len()].copy_from_slice(&DETOUR);
        // SAFETY: the title's thread waits.
        assert!(unsafe { write(entry, &detoured) });
        release();
        assert_eq!(title.join().unwrap(), 7, "the detour runs first");
        // It puts back what it found, and the title runs with its own bytes and argument.
        // SAFETY: nothing runs the page.
        assert!(unsafe { write(entry, &found) });
        assert_eq!(run(41), 42);
        assert_eq!(read(), TITLE);
    }

    #[test]
    fn the_title_is_the_copy_with_the_executables_size_and_link_time() {
        let mut headers = vec![0u8; HEADERS];
        let at = 0x80usize;
        let mut put = |offset: usize, value: u32| {
            headers[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(PE_HEADER_AT, at as u32);
        put(at, u32::from_le_bytes(PE_MARK));
        put(at + TIMESTAMP, 11);
        put(at + SIZE_OF_IMAGE, 22);
        put(at + ENTRY, 33);
        let read = image(&headers).unwrap();
        assert_eq!((read.timestamp, read.size, read.entry), (11, 22, 33));
        assert_eq!(image(&[0; 16]), None);
        assert_eq!(image(&vec![0; HEADERS]), None);
    }

    #[test]
    fn copies_and_games_are_known_by_what_the_runtimes_call_them() {
        for runtime in runtimes::all() {
            let copy = format!(r"C:\cache\{}0011.DLL", runtime.title_prefix.to_uppercase());
            assert!(is_a_copy(&copy), "{copy}");
            let line = ["program", "--x", &runtime.run, r"F:\game.exe", "--execute"];
            let line = line.map(str::to_owned);
            assert_eq!(games(&line), [PathBuf::from(r"F:\game.exe")]);
        }
        assert!(!is_a_copy(r"C:\Windows\System32\kernel32.dll"));
        assert!(games(&["run".to_owned()]).is_empty());
    }
}
