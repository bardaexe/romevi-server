// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The OS boundary of the input (`gate.rs` decides): the game window's procedure, ours ahead
//! of the runtime's, and the runtime's own imports for the keyboard, raw input and the cursor. Also the
//! poll the pages get their input from each frame, as the runtime's `romevi_input_v1` gave it.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::gate::{self, Held, Route, Typing};
use super::os::{self, Hwnd, Msg, Point, Rect};
use crate::pages::host::Pad;

/// The game window, subclassed (0: none yet).
static WINDOW: AtomicUsize = AtomicUsize::new(0);
/// The runtime's procedure, which ours calls.
static PREVIOUS: AtomicIsize = AtomicIsize::new(0);
static TYPING: Mutex<Typing> = Mutex::new(Typing::EMPTY);
/// What the pages held at the last poll, to see them take and let go.
static LAST: AtomicU32 = AtomicU32::new(0);

/// The runtime's imports, as they were: (GetAsyncKeyState, GetRawInputData, ClipCursor, SetCursorPos,
/// SetCursor, SetWindowLongPtrW).
struct Originals {
    async_key: usize,
    raw_input: usize,
    clip: usize,
    cursor_pos: usize,
    cursor: usize,
    window_long: usize,
}

static ORIGINALS: OnceLock<Originals> = OnceLock::new();
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Patch the runtime's program's imports (once). Before any page exists they change nothing.
pub fn install_imports() {
    if INSTALLED.swap(true, Ordering::AcqRel) {
        return;
    }
    let base = os::program_base();
    let patch = |dll: &str, name: &str, ours: usize| -> usize {
        match os::patch_import(base, dll, name, ours) {
            Some(was) => was,
            None => {
                tracing::info!("the runtime's program does not import {name}; left as it is");
                0
            }
        }
    };
    let originals = Originals {
        async_key: patch(
            "user32.dll",
            "GetAsyncKeyState",
            async_key as *const () as usize,
        ),
        raw_input: patch(
            "user32.dll",
            "GetRawInputData",
            raw_input as *const () as usize,
        ),
        clip: patch("user32.dll", "ClipCursor", clip as *const () as usize),
        cursor_pos: patch(
            "user32.dll",
            "SetCursorPos",
            cursor_pos as *const () as usize,
        ),
        cursor: patch("user32.dll", "SetCursor", cursor as *const () as usize),
        window_long: patch(
            "user32.dll",
            "SetWindowLongPtrW",
            window_long as *const () as usize,
        ),
    };
    // GetRawInputBuffer is not imported by the first release read; a later one that does would bypass the
    // neutralising (the self-check's log says which are patched).
    if os::patch_import(
        base,
        "user32.dll",
        "GetRawInputBuffer",
        raw_buffer as *const () as usize,
    )
    .and_then(|was| RAW_BUFFER.set(was).ok())
    .is_some()
    {
        tracing::info!("the runtime's program's GetRawInputBuffer is neutralised too");
    }
    let _ = ORIGINALS.set(originals);
    tracing::info!("input: the runtime's program's keyboard, raw input and cursor imports patched");
}

static RAW_BUFFER: OnceLock<usize> = OnceLock::new();

fn held() -> Held {
    Held::now()
}

unsafe extern "system" fn async_key(vk: i32) -> i16 {
    if gate::async_key_hidden(vk, held()) {
        return 0;
    }
    let original = ORIGINALS.get().map_or(0, |o| o.async_key);
    if original == 0 {
        // SAFETY: the system's own function.
        return unsafe { os::GetAsyncKeyState(vk) };
    }
    // SAFETY: the import's original target, same signature.
    let original: unsafe extern "system" fn(i32) -> i16 = unsafe { std::mem::transmute(original) };
    // SAFETY: as above.
    unsafe { original(vk) }
}

unsafe extern "system" fn raw_input(
    handle: *mut c_void,
    command: u32,
    data: *mut c_void,
    size: *mut u32,
    header: u32,
) -> u32 {
    let Some(original) = ORIGINALS.get().map(|o| o.raw_input).filter(|&o| o != 0) else {
        return u32::MAX;
    };
    type Raw = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut u32, u32) -> u32;
    // SAFETY: the import's original target, same signature.
    let original: Raw = unsafe { std::mem::transmute(original) };
    // SAFETY: the runtime's own arguments, passed on.
    let copied = unsafe { original(handle, command, data, size, header) };
    let held = held();
    if command == os::RID_INPUT
        && !data.is_null()
        && copied != 0
        && copied != u32::MAX
        && held.focus()
    {
        // SAFETY: Windows just wrote `copied` bytes there.
        let bytes = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), copied as usize) };
        if let Some(wheel) = gate::neutralise_raw(bytes, held) {
            typing().wheel(wheel, false);
        }
    }
    copied
}

unsafe extern "system" fn raw_buffer(data: *mut c_void, size: *mut u32, header: u32) -> u32 {
    let Some(&original) = RAW_BUFFER.get() else {
        return u32::MAX;
    };
    type Buffer = unsafe extern "system" fn(*mut c_void, *mut u32, u32) -> u32;
    // SAFETY: the import's original target, same signature.
    let original: Buffer = unsafe { std::mem::transmute(original) };
    // SAFETY: the runtime's own arguments, passed on.
    let count = unsafe { original(data, size, header) };
    let held = held();
    if data.is_null() || count == 0 || count == u32::MAX || !held.focus() {
        return count;
    }
    // Each RAWINPUT is `dwSize` long, aligned to 8 (NEXTRAWINPUTBLOCK).
    let mut at = data.cast::<u8>();
    for _ in 0..count {
        // SAFETY: Windows wrote `count` blocks, each starting with its header.
        let length = unsafe { at.add(4).cast::<u32>().read_unaligned() } as usize;
        if length < 24 {
            break;
        }
        // SAFETY: as above.
        let block = unsafe { std::slice::from_raw_parts_mut(at, length) };
        if let Some(wheel) = gate::neutralise_raw(block, held) {
            typing().wheel(wheel, false);
        }
        // SAFETY: the next block.
        at = unsafe { at.add(length.next_multiple_of(8)) };
    }
    count
}

unsafe extern "system" fn clip(rect: *const Rect) -> i32 {
    let rect = if held().pointer {
        std::ptr::null()
    } else {
        rect
    };
    let original = ORIGINALS.get().map_or(0, |o| o.clip);
    if original == 0 {
        // SAFETY: the system's own function.
        return unsafe { os::ClipCursor(rect) };
    }
    // SAFETY: the import's original target.
    let original: unsafe extern "system" fn(*const Rect) -> i32 =
        unsafe { std::mem::transmute(original) };
    // SAFETY: as above.
    unsafe { original(rect) }
}

unsafe extern "system" fn cursor_pos(x: i32, y: i32) -> i32 {
    if held().pointer {
        // The page has the mouse: the runtime's camera does not pull it back.
        return 1;
    }
    let original = ORIGINALS.get().map_or(0, |o| o.cursor_pos);
    if original == 0 {
        return 0;
    }
    // SAFETY: the import's original target.
    let original: unsafe extern "system" fn(i32, i32) -> i32 =
        unsafe { std::mem::transmute(original) };
    // SAFETY: as above.
    unsafe { original(x, y) }
}

/// The cursor the pages ask for; the arrow for a shape not known.
fn asked_cursor() -> *mut c_void {
    let name = os::CURSORS
        .get(gate::cursor() as usize)
        .unwrap_or(&os::CURSORS[0]);
    // SAFETY: a system cursor, by its number.
    unsafe { os::LoadCursorW(std::ptr::null_mut(), *name as *const u16) }
}

unsafe extern "system" fn cursor(cursor: *mut c_void) -> *mut c_void {
    let cursor = if held().pointer {
        asked_cursor()
    } else {
        cursor
    };
    let original = ORIGINALS.get().map_or(0, |o| o.cursor);
    if original == 0 {
        // SAFETY: the system's own function.
        return unsafe { os::SetCursor(cursor) };
    }
    // SAFETY: the import's original target.
    let original: unsafe extern "system" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(original) };
    // SAFETY: as above.
    unsafe { original(cursor) }
}

/// The runtime setting its window's procedure again after ours went in: it becomes the one ours
/// calls, and ours stays first.
unsafe extern "system" fn window_long(hwnd: Hwnd, index: i32, value: isize) -> isize {
    let original = ORIGINALS.get().map_or(0, |o| o.window_long);
    if index == os::GWLP_WNDPROC && hwnd as usize == WINDOW.load(Ordering::Acquire) && value != 0 {
        return PREVIOUS.swap(value, Ordering::AcqRel);
    }
    if original == 0 {
        // SAFETY: the system's own function.
        return unsafe { os::SetWindowLongPtrW(hwnd, index, value) };
    }
    // SAFETY: the import's original target.
    let original: unsafe extern "system" fn(Hwnd, i32, isize) -> isize =
        unsafe { std::mem::transmute(original) };
    // SAFETY: as above.
    unsafe { original(hwnd, index, value) }
}

fn typing() -> std::sync::MutexGuard<'static, Typing> {
    TYPING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Put our procedure ahead of the runtime's on `hwnd` (the swap chain's window), once.
pub fn subclass(hwnd: Hwnd) {
    if hwnd.is_null()
        || WINDOW
            .compare_exchange(0, hwnd as usize, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    // The runtime's procedure first, so ours never runs without it.
    // SAFETY: a window of this process.
    let current = unsafe { os::GetWindowLongPtrW(hwnd, os::GWLP_WNDPROC) };
    if current == 0 {
        tracing::warn!("input: the game window has no procedure to follow");
        WINDOW.store(0, Ordering::Release);
        return;
    }
    PREVIOUS.store(current, Ordering::Release);
    // SAFETY: a window of this process; SetWindowLongPtrW works across its threads.
    let previous = unsafe {
        os::SetWindowLongPtrW(
            hwnd,
            os::GWLP_WNDPROC,
            procedure as *const () as usize as isize,
        )
    };
    if previous == 0 {
        tracing::warn!("input: the game window could not be subclassed");
        WINDOW.store(0, Ordering::Release);
        return;
    }
    PREVIOUS.store(previous, Ordering::Release);
    tracing::info!("input: the game window's procedure is ROME VI's, then the runtime's");
}

const WM_KILLFOCUS: u32 = 0x0008;

unsafe extern "system" fn procedure(
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    let previous = PREVIOUS.load(Ordering::Acquire);
    let pass = || {
        // SAFETY: the runtime's procedure with the message as it came.
        unsafe { os::CallWindowProcW(previous, hwnd, message, wparam, lparam) }
    };
    let decided = std::panic::catch_unwind(|| {
        let route = gate::route(message, wparam, lparam, held());
        heard(&TYPING, message, wparam, route, || text_waits(hwnd));
        route
    });
    match decided.unwrap_or(Route::Pass) {
        Route::Pass | Route::KeyUp(_) => pass(),
        Route::Cursor => {
            // SAFETY: a system cursor, while a page has the mouse.
            unsafe { os::SetCursor(asked_cursor()) };
            1
        }
        Route::Swallow
        | Route::KeyDown(_)
        | Route::KeyUpSwallowed(_)
        | Route::Text(_)
        | Route::Wheel(_) => 0,
    }
}

/// Whether this thread's queue has the text of the key that went down. Windows first delivers what other
/// threads sent to the window, and so may call [`procedure`] again before this returns: never asked
/// while a lock is held that the procedure takes.
fn text_waits(hwnd: Hwnd) -> bool {
    let mut msg = Msg {
        hwnd,
        message: 0,
        wparam: 0,
        lparam: 0,
        time: 0,
        pt: Point::default(),
        private: 0,
    };
    // SAFETY: this thread's queue; nothing is removed.
    unsafe { os::PeekMessageW(&mut msg, hwnd, gate::WM_CHAR, gate::WM_SYSDEADCHAR, 0) != 0 }
}

/// Keep what a message says of the keys, the text and the wheel. `text_waits` is asked before `typing`
/// is locked ([`text_waits`]).
fn heard(
    typing: &Mutex<Typing>,
    message: u32,
    wparam: usize,
    route: Route,
    text_waits: impl FnOnce() -> bool,
) {
    let key = (wparam & 0xFF) as u32;
    let down = matches!(message, gate::WM_KEYDOWN | gate::WM_SYSKEYDOWN);
    let text = down && text_waits();
    let mut typing = typing.lock().unwrap_or_else(|e| e.into_inner());
    match (message, route) {
        _ if down => typing.key_down(key, text),
        (gate::WM_KEYUP | gate::WM_SYSKEYUP, _) => typing.key_up(key),
        (gate::WM_CHAR | gate::WM_SYSCHAR, _) => {
            if let Some(ch) = char::from_u32(wparam as u32) {
                typing.text(ch);
            }
        }
        (gate::WM_MOUSEWHEEL, Route::Wheel(delta)) => typing.wheel(delta, true),
        (WM_KILLFOCUS, _) => typing.clear(),
        _ => {}
    }
}

/// The poll with the pad after it, as `romevi_input_v1` takes it.
#[repr(C)]
struct WithPad {
    input: crate::pages::host::Input,
    pad: Pad,
}

/// The pad for a poll. The runtime makes a pad of the player's keys and mouse too, so while any of
/// them is down and the runtime still hears it, the pad is not the player's hands on one.
fn pad_of(before: Held, keys: &[u32], button_down: bool) -> Pad {
    if before.keyboard || (keys.is_empty() && !button_down) {
        super::gameinput::pad(Instant::now())
    } else {
        Pad::default()
    }
}

/// The mouse's buttons, by their virtual keys.
const BUTTONS: [i32; 3] = [1, 2, 4];

/// One poll for the pages, each frame from the present hook: the keys, the pointer and the
/// wheel to `crate::pages::host`, which answers what the pages take; that answer is what the gates
/// hold until the next poll.
pub fn poll() {
    let hwnd = WINDOW.load(Ordering::Acquire) as Hwnd;
    let before = Held::from_bits(LAST.load(Ordering::Acquire));
    let (mut keys, wheel) = typing().poll();
    let mut flags = 0u32;
    let mut pointer = (-1, -1, 0u32, 0u32);
    let mut pad = Pad::default();
    // SAFETY: user32 queries on this process's window, into locals.
    unsafe {
        let front = os::GetForegroundWindow();
        let mut pid = 0;
        os::GetWindowThreadProcessId(front, &mut pid);
        if hwnd.is_null() || pid != os::GetCurrentProcessId() {
            flags |= 2;
        } else {
            let down = BUTTONS.map(|button| (button, os::GetAsyncKeyState(button) < 0));
            pad = pad_of(before, &keys, down.iter().any(|(_, down)| *down));
            if before.pointer {
                let pressed = down.iter().filter(|(_, down)| *down);
                keys.extend(pressed.map(|(button, _)| *button as u32));
            }
            let mut point = Point::default();
            let mut rect = Rect::default();
            if os::GetCursorPos(&mut point) != 0
                && os::ScreenToClient(hwnd, &mut point) != 0
                && os::GetClientRect(hwnd, &mut rect) != 0
            {
                pointer = (
                    point.x,
                    point.y,
                    rect.right.max(0) as u32,
                    rect.bottom.max(0) as u32,
                );
            }
        }
    }
    let input = crate::pages::host::Input {
        size: size_of::<WithPad>() as u32,
        version: 1,
        keys: keys.as_ptr(),
        count: keys.len(),
        flags,
        x: pointer.0,
        y: pointer.1,
        width: pointer.2,
        height: pointer.3,
        wheel,
        dpi: dpi(hwnd),
    };
    let poll = WithPad { input, pad };
    // SAFETY: a valid input for the call with the pad after it, as its size says, and its keys for
    // their count.
    let taken = unsafe { crate::attach::romevi_input_v1((&raw const poll).cast()) };
    gate::set(taken);
    LAST.store(taken, Ordering::Release);
    let now = Held::from_bits(taken);
    if now.pointer && !before.pointer {
        // The page takes the mouse: free the cursor the runtime clipped for its camera.
        // SAFETY: the system's own function.
        unsafe { os::ClipCursor(std::ptr::null()) };
    }
    if !now.focus() && before.focus() {
        typing().clear();
    }
}

fn dpi(hwnd: Hwnd) -> u32 {
    type Dpi = unsafe extern "system" fn(Hwnd) -> u32;
    static GET: OnceLock<usize> = OnceLock::new();
    let at = *GET.get_or_init(|| os::export("user32.dll", c"GetDpiForWindow").unwrap_or(0));
    if at == 0 || hwnd.is_null() {
        return 96;
    }
    // SAFETY: the export has this signature.
    let get: Dpi = unsafe { std::mem::transmute(at) };
    // SAFETY: a window of this process.
    match unsafe { get(hwnd) } {
        0 => 96,
        dpi => dpi,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While Windows is asked for a key's text it may call the window's procedure again, with a message
    /// another thread sent. With the lock held then, the window's thread waited for itself for ever,
    /// and the next frame waited for it.
    #[test]
    fn a_message_that_comes_while_a_keys_text_is_looked_for_is_heard_too() {
        const ENTER: usize = 0x0D;
        const SHIFT: usize = 0x10;
        let typing = Mutex::new(Typing::EMPTY);
        let nothing_more = || panic!("only a key that goes down has text");
        for message in [gate::WM_KEYDOWN, gate::WM_SYSKEYDOWN] {
            heard(&typing, message, ENTER, Route::Pass, || {
                assert!(
                    typing.try_lock().is_ok(),
                    "the lock is held while Windows is asked"
                );
                heard(&typing, WM_KILLFOCUS, 0, Route::Pass, nothing_more);
                heard(&typing, gate::WM_KEYDOWN, SHIFT, Route::Pass, || false);
                false
            });
            let (keys, _) = typing.lock().unwrap().poll();
            assert_eq!(keys, [ENTER as u32, SHIFT as u32]);
        }
    }

    #[test]
    fn a_pad_made_of_the_players_keys_is_not_theirs() {
        let free = Held::from_bits(0);
        assert_eq!(pad_of(free, &[0x20], false), Pad::default());
        assert_eq!(pad_of(free, &[], true), Pad::default());
        // The poll's share for the pad lies right after it.
        assert_eq!(
            std::mem::offset_of!(WithPad, pad),
            size_of::<crate::pages::host::Input>()
        );
        assert_eq!(size_of::<WithPad>(), 80);
    }
}
