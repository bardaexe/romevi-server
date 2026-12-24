// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The title's boundary of the input: the GameInput interface the title gets from its own
//! import of `gameinput.dll` (ordinal 1, `GameInputCreate`; the runtime binds it to its own
//! implementation). The framework points that import slot at its own `GameInputCreate`, which
//! calls the runtime's and hands the title a wrapper; the wrapper hands out wrapped readings. While a
//! page has the keyboard, a reading's gamepad, keys and every other pad read as idle; while it
//! has the mouse, the mouse rests (`gate::MouseRest`). Nothing of the runtime's objects is changed:
//! a wrapper forwards every other method to the object it wraps.
//!
//! The method numbers are the GDK's GameInput (v0) as the console title uses it, the same the runtime
//! implements: `IGameInput` has 22 methods, `IGameInputReading` 25.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::gate::{Held, MouseRest};
use crate::pages::host::Pad;

type Hresult = i32;
const E_POINTER: Hresult = 0x8000_4003_u32 as i32;

const INPUT_METHODS: usize = 22;
const READING_METHODS: usize = 25;

/// A wrapper: its own table, the object it wraps (which holds one reference for it), its count.
#[repr(C)]
struct Wrapper {
    table: *const usize,
    inner: *mut c_void,
    count: AtomicU32,
}

/// The tables, made once: forwarding thunks for every method, ours where it matters.
struct Tables {
    input: Box<[usize; INPUT_METHODS]>,
    reading: Box<[usize; READING_METHODS]>,
}

static TABLES: OnceLock<Option<Tables>> = OnceLock::new();
/// The runtime's `GameInputCreate`, from the title's import slot.
static CREATE: AtomicUsize = AtomicUsize::new(0);
static MOUSE: Mutex<MouseRest> = Mutex::new(MouseRest::new());
/// The pad as the title last read it, before anything of it was hidden, and when.
static PAD: Mutex<Option<(Instant, Pad)>> = Mutex::new(None);
/// A pad read longer ago than this is not held any more: the title reads it every frame.
const PAD_FRESH: Duration = Duration::from_millis(250);

/// The pad at `now`: at rest when the title has not read one lately.
pub fn pad(now: Instant) -> Pad {
    let read = *PAD.lock().unwrap_or_else(|e| e.into_inner());
    read.filter(|(at, _)| now.saturating_duration_since(*at) <= PAD_FRESH)
        .map_or_else(Pad::default, |(_, pad)| pad)
}

/// A forwarding thunk for method `n`: `mov rcx, [rcx+8]` (the wrapped object), then jump to
/// its own method `n`, every other register as the caller left it.
fn thunk(n: usize) -> [u8; 16] {
    let mut code = [0xCC; 16];
    code[..7].copy_from_slice(&[0x48, 0x8B, 0x49, 0x08, 0x48, 0x8B, 0x01]);
    code[7..9].copy_from_slice(&[0xFF, 0xA0]);
    code[9..13].copy_from_slice(&((n * 8) as u32).to_le_bytes());
    code
}

fn tables() -> Option<&'static Tables> {
    TABLES
        .get_or_init(|| {
            let mut code = Vec::with_capacity(READING_METHODS * 16);
            for n in 0..READING_METHODS {
                code.extend(thunk(n));
            }
            let page = romevi_game::callhook::place(tables as *const () as usize, &code).ok()?;
            let forward = |n: usize| page + n * 16;
            let mut input: [usize; INPUT_METHODS] = std::array::from_fn(forward);
            input[0] = query as *const () as usize;
            input[1] = add_ref as *const () as usize;
            input[2] = release as *const () as usize;
            input[4] = current_reading as *const () as usize;
            input[5] = next_reading as *const () as usize;
            input[6] = previous_reading as *const () as usize;
            input[7] = temporal_reading as *const () as usize;
            let mut reading: [usize; READING_METHODS] = std::array::from_fn(forward);
            reading[0] = query as *const () as usize;
            reading[1] = add_ref as *const () as usize;
            reading[2] = release as *const () as usize;
            reading[8] = axis_count as *const () as usize;
            reading[9] = axis_state as *const () as usize;
            reading[11] = button_state as *const () as usize;
            reading[13] = switch_state as *const () as usize;
            reading[14] = key_count as *const () as usize;
            reading[15] = key_state as *const () as usize;
            reading[16] = mouse_state as *const () as usize;
            reading[17] = touch_count as *const () as usize;
            reading[18] = touch_state as *const () as usize;
            reading[20] = arcade_stick as *const () as usize;
            reading[21] = flight_stick as *const () as usize;
            reading[22] = gamepad as *const () as usize;
            reading[23] = racing_wheel as *const () as usize;
            reading[24] = ui_navigation as *const () as usize;
            Some(Tables {
                input: Box::new(input),
                reading: Box::new(reading),
            })
        })
        .as_ref()
}

/// Point the title's import slot (at `slot`, in the title's import address table, which the runtime
/// has bound) at ours. Call before any title code runs.
///
/// # Safety
/// `slot` is the title's `gameinput.dll` ordinal 1 slot, bound, and no title thread runs.
pub unsafe fn install(slot: usize) -> Result<(), String> {
    tables().ok_or("no page for the GameInput wrappers")?;
    let mut bound = [0u8; 8];
    if !super::os::read(slot, &mut bound) {
        return Err("the title's GameInput import cannot be read".into());
    }
    let bound = usize::from_le_bytes(bound);
    if bound == 0 {
        return Err("the title's GameInput import is not bound".into());
    }
    CREATE.store(bound, Ordering::Release);
    // SAFETY: the caller's slot.
    unsafe { romevi_game::callhook::write_slot(slot, create as *const () as usize) }
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn wrap(inner: *mut c_void, table: &[usize]) -> *mut c_void {
    Box::into_raw(Box::new(Wrapper {
        table: table.as_ptr(),
        inner,
        count: AtomicU32::new(1),
    }))
    .cast()
}

fn is_wrapper(object: *mut c_void, table: &[usize]) -> bool {
    !object.is_null() && {
        let mut first = [0u8; 8];
        super::os::read(object as usize, &mut first)
            && usize::from_le_bytes(first) == table.as_ptr() as usize
    }
}

/// The object a wrapper wraps, or the object itself.
fn unwrap_reading(object: *mut c_void) -> *mut c_void {
    match tables() {
        // SAFETY: a wrapper of ours.
        Some(t) if is_wrapper(object, &t.reading[..]) => unsafe {
            (*object.cast::<Wrapper>()).inner
        },
        _ => object,
    }
}

/// The wrapped object's method `n`.
///
/// # Safety
/// `this` is a wrapper of ours; `F` is the method's signature.
unsafe fn method<F: Copy>(this: *mut c_void, n: usize) -> (*mut c_void, F) {
    // SAFETY: the caller's promise: a wrapper, whose object is a COM object with that method.
    unsafe {
        let inner = (*this.cast::<Wrapper>()).inner;
        let table = *inner.cast::<*const usize>();
        (inner, std::mem::transmute_copy(&*table.add(n)))
    }
}

fn keyboard_held() -> bool {
    Held::now().keyboard
}

unsafe extern "system" fn create(out: *mut *mut c_void) -> Hresult {
    let original = CREATE.load(Ordering::Acquire);
    if original == 0 || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: the runtime's GameInputCreate.
    let original: unsafe extern "system" fn(*mut *mut c_void) -> Hresult =
        unsafe { std::mem::transmute(original) };
    // SAFETY: the title's argument, passed on.
    let result = unsafe { original(out) };
    if result < 0 {
        return result;
    }
    // SAFETY: on success, `out` holds the object.
    let inner = unsafe { *out };
    if let Some(tables) = tables()
        && !inner.is_null()
    {
        // SAFETY: as above.
        unsafe { *out = wrap(inner, &tables.input[..]) };
        tracing::info!("input: the title's GameInput is ROME VI's wrapper over the runtime's");
    }
    result
}

unsafe extern "system" fn query(
    this: *mut c_void,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> Hresult {
    if out.is_null() {
        return E_POINTER;
    }
    type Query = unsafe extern "system" fn(*mut c_void, *const c_void, *mut *mut c_void) -> Hresult;
    // SAFETY: a wrapper; QueryInterface is method 0.
    let (inner, query) = unsafe { method::<Query>(this, 0) };
    // SAFETY: the caller's arguments, on the wrapped object.
    let result = unsafe { query(inner, iid, out) };
    // SAFETY: on success, `out` holds a referenced object.
    if result >= 0 && unsafe { *out } == inner {
        // The same object: the caller keeps the wrapper, not what it wraps.
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        // SAFETY: Release is method 2; the reference just taken goes back.
        unsafe {
            let (_, release) = method::<Release>(this, 2);
            release(inner);
            add_ref(this);
            *out = this;
        }
    } else if result < 0 {
        // SAFETY: as above.
        unsafe { *out = std::ptr::null_mut() };
    }
    result
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: a wrapper of ours.
    unsafe {
        (*this.cast::<Wrapper>())
            .count
            .fetch_add(1, Ordering::AcqRel)
            + 1
    }
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: a wrapper of ours.
    let left = unsafe {
        (*this.cast::<Wrapper>())
            .count
            .fetch_sub(1, Ordering::AcqRel)
    } - 1;
    if left == 0 {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        // SAFETY: the last reference: the wrapped object's goes, then the wrapper.
        unsafe {
            let (inner, release) = method::<Release>(this, 2);
            release(inner);
            drop(Box::from_raw(this.cast::<Wrapper>()));
        }
    }
    left
}

/// Wrap the reading a method put in `out`.
fn wrap_out(result: Hresult, out: *mut *mut c_void) -> Hresult {
    if result >= 0
        && !out.is_null()
        && let Some(tables) = tables()
    {
        // SAFETY: on success, `out` holds a referenced reading (or null).
        unsafe {
            if !(*out).is_null() {
                *out = wrap(*out, &tables.reading[..]);
            }
        }
    }
    result
}

unsafe extern "system" fn current_reading(
    this: *mut c_void,
    kind: u32,
    device: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> Hresult;
    // SAFETY: a wrapper; the method's number and signature.
    let (inner, f) = unsafe { method::<F>(this, 4) };
    // SAFETY: the title's arguments.
    wrap_out(unsafe { f(inner, kind, device, out) }, out)
}

unsafe extern "system" fn next_reading(
    this: *mut c_void,
    reference: *mut c_void,
    kind: u32,
    device: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult;
    // SAFETY: as above.
    let (inner, f) = unsafe { method::<F>(this, 5) };
    // SAFETY: the reference reading as the runtime gave it.
    wrap_out(
        unsafe { f(inner, unwrap_reading(reference), kind, device, out) },
        out,
    )
}

unsafe extern "system" fn previous_reading(
    this: *mut c_void,
    reference: *mut c_void,
    kind: u32,
    device: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult;
    // SAFETY: as above.
    let (inner, f) = unsafe { method::<F>(this, 6) };
    // SAFETY: as above.
    wrap_out(
        unsafe { f(inner, unwrap_reading(reference), kind, device, out) },
        out,
    )
}

unsafe extern "system" fn temporal_reading(
    this: *mut c_void,
    timestamp: u64,
    device: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(*mut c_void, u64, *mut c_void, *mut *mut c_void) -> Hresult;
    // SAFETY: as above.
    let (inner, f) = unsafe { method::<F>(this, 7) };
    // SAFETY: the title's arguments.
    wrap_out(unsafe { f(inner, timestamp, device, out) }, out)
}

/// A reading's count method: 0 while the keyboard is held.
macro_rules! count {
    ($name:ident, $n:expr) => {
        unsafe extern "system" fn $name(this: *mut c_void) -> u32 {
            type F = unsafe extern "system" fn(*mut c_void) -> u32;
            // SAFETY: a wrapper; the method's number and signature.
            let (inner, f) = unsafe { method::<F>(this, $n) };
            // SAFETY: as above.
            let count = unsafe { f(inner) };
            if keyboard_held() { 0 } else { count }
        }
    };
}

count!(axis_count, 8);
count!(key_count, 14);
count!(touch_count, 17);

/// A reading's array method (`count`, then the array): while the keyboard is held, nothing is
/// read (`zero` false) or every element reads as idle, zero (`zero` true).
macro_rules! array {
    ($name:ident, $n:expr, $size:expr, $zero:expr) => {
        unsafe extern "system" fn $name(this: *mut c_void, count: u32, out: *mut u8) -> u32 {
            type F = unsafe extern "system" fn(*mut c_void, u32, *mut u8) -> u32;
            // SAFETY: a wrapper; the method's number and signature.
            let (inner, f) = unsafe { method::<F>(this, $n) };
            // SAFETY: the title's arguments.
            let written = unsafe { f(inner, count, out) };
            if !keyboard_held() {
                return written;
            }
            if $zero && !out.is_null() {
                // SAFETY: the title gave room for `count` elements; `written` were filled.
                unsafe { std::ptr::write_bytes(out, 0, written.min(count) as usize * $size) };
                return written;
            }
            0
        }
    };
}

// Axes: none read (an idle axis is not 0 on every device). Buttons: up. Switches: centred (0).
array!(axis_state, 9, 4, false);
array!(button_state, 11, 1, true);
array!(switch_state, 13, 4, true);
// Keys and touches: none.
array!(key_state, 15, 12, false);
array!(touch_state, 18, 40, false);

/// A reading's state method (`out` a struct of `$size` bytes): idle, zero, while the keyboard
/// is held.
macro_rules! state {
    ($name:ident, $n:expr, $size:expr) => {
        unsafe extern "system" fn $name(this: *mut c_void, out: *mut u8) -> bool {
            type F = unsafe extern "system" fn(*mut c_void, *mut u8) -> bool;
            // SAFETY: a wrapper; the method's number and signature.
            let (inner, f) = unsafe { method::<F>(this, $n) };
            // SAFETY: the title's arguments.
            let read = unsafe { f(inner, out) };
            if read && keyboard_held() && !out.is_null() {
                // SAFETY: the title's struct of that size.
                unsafe { std::ptr::write_bytes(out, 0, $size) };
            }
            read
        }
    };
}

// GameInputArcadeStickState (buttons), GameInputFlightStickState (buttons, hat, roll, pitch,
// yaw, throttle),
// GameInputRacingWheelState (buttons, gear, wheel, throttle, brake, clutch, handbrake),
// GameInputUiNavigationState (buttons).
state!(arcade_stick, 20, 4);
state!(flight_stick, 21, 24);
state!(racing_wheel, 23, 28);
state!(ui_navigation, 24, 4);

/// GameInputGamepadState: the buttons, two triggers, then the sticks (left x, y, right x, y).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GamepadState {
    buttons: u32,
    triggers: [f32; 2],
    sticks: [f32; 4],
}
const _: () = assert!(size_of::<GamepadState>() == 28);

/// The gamepad's state: kept for the overlay ([`pad`]), and idle for the title while the keyboard is
/// held.
unsafe extern "system" fn gamepad(this: *mut c_void, out: *mut u8) -> bool {
    type F = unsafe extern "system" fn(*mut c_void, *mut u8) -> bool;
    // SAFETY: a wrapper; the method's number and signature.
    let (inner, f) = unsafe { method::<F>(this, 22) };
    // SAFETY: the title's arguments.
    let read = unsafe { f(inner, out) };
    if !read || out.is_null() {
        return read;
    }
    let out = out.cast::<GamepadState>();
    // SAFETY: the title's struct, just filled.
    let state = unsafe { out.read_unaligned() };
    let [left_x, left_y, right_x, right_y] = state.sticks;
    *PAD.lock().unwrap_or_else(|e| e.into_inner()) = Some((
        Instant::now(),
        Pad {
            buttons: state.buttons,
            left_x,
            left_y,
            right_x,
            right_y,
            spare: 0,
        },
    ));
    if keyboard_held() {
        // SAFETY: as above.
        unsafe { out.write_unaligned(GamepadState::default()) };
    }
    read
}

/// GameInputMouseState: buttons (4 bytes, then 4 of padding), position x, y, wheel x, y
/// (i64 each). While the pointer is held: no buttons, and it rests.
unsafe extern "system" fn mouse_state(this: *mut c_void, out: *mut u8) -> bool {
    type F = unsafe extern "system" fn(*mut c_void, *mut u8) -> bool;
    // SAFETY: a wrapper; the method's number and signature.
    let (inner, f) = unsafe { method::<F>(this, 16) };
    // SAFETY: the title's arguments.
    let read = unsafe { f(inner, out) };
    if !read || out.is_null() {
        return read;
    }
    let held = Held::now().pointer;
    // SAFETY: the title's 40-byte struct, just filled.
    unsafe {
        let axes = out.add(8).cast::<[i64; 4]>();
        let real = axes.read_unaligned();
        let shown = MOUSE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .apply(real, held);
        axes.write_unaligned(shown);
        if held {
            out.cast::<u32>().write_unaligned(0);
        }
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forwarding_thunk_loads_the_wrapped_object_and_jumps_to_its_method() {
        // mov rcx,[rcx+8]; mov rax,[rcx]; jmp [rax+0xb0]
        assert_eq!(
            &thunk(22)[..13],
            &[
                0x48, 0x8B, 0x49, 0x08, 0x48, 0x8B, 0x01, 0xFF, 0xA0, 0xB0, 0, 0, 0
            ]
        );
    }

    // A pretend reading of the runtime's: gamepad state with the X button, two keys, a moving mouse.
    #[repr(C)]
    struct Fake {
        table: *const usize,
        count: AtomicU32,
    }

    unsafe extern "system" fn fake_release(this: *mut c_void) -> u32 {
        // SAFETY: the test's fake.
        unsafe { (*this.cast::<Fake>()).count.fetch_sub(1, Ordering::AcqRel) - 1 }
    }
    unsafe extern "system" fn fake_gamepad(_: *mut c_void, out: *mut u8) -> bool {
        // SAFETY: the caller's 28 bytes.
        unsafe {
            std::ptr::write_bytes(out, 0, 28);
            out.cast::<u32>().write_unaligned(0x10); // X
            out.add(12).cast::<f32>().write_unaligned(0.75); // left stick x
        }
        true
    }
    unsafe extern "system" fn fake_keys(_: *mut c_void, count: u32, _: *mut u8) -> u32 {
        count.min(2)
    }
    unsafe extern "system" fn fake_mouse(_: *mut c_void, out: *mut u8) -> bool {
        static X: AtomicU32 = AtomicU32::new(0);
        // SAFETY: the caller's 40 bytes.
        unsafe {
            std::ptr::write_bytes(out, 0, 40);
            out.cast::<u32>().write_unaligned(1);
            out.add(8)
                .cast::<i64>()
                .write_unaligned(i64::from(X.fetch_add(10, Ordering::SeqCst)));
        }
        true
    }

    #[test]
    fn a_wrapped_reading_is_idle_while_a_page_holds_the_input() {
        let tables = tables().expect("a page for the thunks");
        let mut table = [0usize; READING_METHODS];
        table[2] = fake_release as *const () as usize;
        table[15] = fake_keys as *const () as usize;
        table[16] = fake_mouse as *const () as usize;
        table[22] = fake_gamepad as *const () as usize;
        let fake = Box::into_raw(Box::new(Fake {
            table: table.as_ptr(),
            count: AtomicU32::new(1),
        }));
        let reading = wrap(fake.cast(), &tables.reading[..]);
        assert!(is_wrapper(reading, &tables.reading[..]));
        assert_eq!(unwrap_reading(reading), fake.cast());

        let pad = |reading: *mut c_void| {
            let mut state = [0u8; 28];
            // SAFETY: a wrapper over the fake.
            assert!(unsafe { gamepad(reading, state.as_mut_ptr()) });
            u32::from_le_bytes(state[..4].try_into().unwrap())
        };
        let keys = |reading: *mut c_void| {
            let mut out = [0u8; 36];
            // SAFETY: as above.
            unsafe { key_state(reading, 3, out.as_mut_ptr()) }
        };
        let mouse = |reading: *mut c_void| {
            let mut out = [0u8; 40];
            // SAFETY: as above.
            assert!(unsafe { mouse_state(reading, out.as_mut_ptr()) });
            (
                u32::from_le_bytes(out[..4].try_into().unwrap()),
                i64::from_le_bytes(out[8..16].try_into().unwrap()),
            )
        };

        super::super::gate::set(0);
        assert_eq!(pad(reading), 0x10);
        assert_eq!(keys(reading), 2);
        assert_eq!(mouse(reading), (1, 0));
        super::super::gate::set(crate::pages::host::KEYBOARD | crate::pages::host::POINTER);
        assert_eq!(pad(reading), 0);
        // The overlay still has it, for as long as the title goes on reading.
        let now = Instant::now();
        let kept = super::pad(now);
        assert_eq!((kept.buttons, kept.left_x), (0x10, 0.75));
        assert_eq!(super::pad(now + PAD_FRESH * 2), Pad::default());
        assert_eq!(keys(reading), 0);
        // The mouse rests where it was: x stays 10 while it moves on to 20 and 30.
        assert_eq!(mouse(reading), (0, 10));
        assert_eq!(mouse(reading), (0, 10));
        super::super::gate::set(0);
        assert_eq!(pad(reading), 0x10);
        // Let go: it goes on from where it rested.
        assert_eq!(mouse(reading), (1, 10));

        // The wrapper's last release releases the runtime's reading and goes.
        // SAFETY: the wrapper's one reference.
        assert_eq!(unsafe { release(reading) }, 0);
        // SAFETY: the fake, still ours.
        assert_eq!(unsafe { (*fake).count.load(Ordering::SeqCst) }, 0);
        // SAFETY: made by Box above.
        drop(unsafe { Box::from_raw(fake) });
    }
}
