// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/carinput.rs` (`read_inputs`, `forced_in`, `waiting_value`, `write_forced`), from
// GotTwoApples by TideOPL as FasterMP's file says (see `mod.rs`). Changed by the ROME VI
// contributors, 2026: each call into the title goes through ROME VI's guard under the game's
// native lock, and the waiting writes are read with the runtime's guarded read. The gearbox's
// lookup (`gearbox`, `What::Find`) is ROME VI's own, for the drivetrain reading (`drivetrain.rs`).

//! The calls into the title: the component found and read, or written, under the game's native
//! lock, as the natives that reach it are; or the gearbox component only found, the same way.

use std::ffi::c_void;

use crate::image::{HEAP, Image, plausible};

use super::sites::{self, Value, component, key64};

/// What a call does once it has the component.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Read,
    Write,
    /// Only the component found: `component_of` is then another lookup.
    Find,
}

/// One call into the component: the lock, the functions, the vehicle, and what comes back.
#[repr(C)]
struct Call {
    lock: u64,
    acquire: u64,
    release: u64,
    component_of: u64,
    /// The getters of steering, throttle, brake and handbrake, or the store (first) to write.
    functions: [u64; 4],
    id: u32,
    what: What,
    /// What the controls read, or the values to write.
    values: [Value; 4],
    /// The component found.
    component: u64,
}

unsafe extern "C" fn run(argument: *mut c_void) {
    // SAFETY: `argument` is a `Call` on its caller's stack, its functions the title's own, whose
    // entry bytes were checked; they are called as the title's natives call them, under its lock.
    unsafe {
        let call = &mut *argument.cast::<Call>();
        let acquire: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let release: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        let component_of: unsafe extern "C" fn(u32) -> u64 =
            std::mem::transmute(call.component_of as usize);
        acquire(call.lock);
        let found = component_of(call.id);
        call.component = found;
        if plausible(found) {
            match call.what {
                What::Read => read_into(call, found),
                What::Write => store(call, found),
                What::Find => {}
            }
        }
        release(call.lock);
    }
}

/// The four getters into `call.values`.
///
/// # Safety
/// From [`run`], with `found` the vehicle's live component.
unsafe fn read_into(call: &mut Call, found: u64) {
    // SAFETY: the caller's promise.
    unsafe {
        for index in 0..3 {
            let getter: unsafe extern "C" fn(u64) -> f32 =
                std::mem::transmute(call.functions[index] as usize);
            call.values[index] = Value::float(getter(found));
        }
        let handbrake: unsafe extern "C" fn(u64) -> u8 =
            std::mem::transmute(call.functions[3] as usize);
        call.values[3] = Value::float(f32::from(handbrake(found) & 1));
    }
}

/// Each value given to its forced write still waiting on the component, or stored forced. The
/// title's own store overwrites a waiting write in place too, with no lock of its own; this
/// changes four aligned bytes of one, on the same thread and under the same lock.
///
/// # Safety
/// From [`run`], with `found` the vehicle's live component.
unsafe fn store(call: &mut Call, found: u64) {
    let waiting_on = |key| Image::get().and_then(|image| waiting(image, found, key));
    // SAFETY: the caller's promise; a waiting value's address was read from the component's
    // list just now, under the lock.
    unsafe {
        let store: unsafe extern "C" fn(u32, u64, *const Value, u32) =
            std::mem::transmute(call.functions[0] as usize);
        for (index, key) in sites::KEYS.iter().enumerate() {
            match waiting_on(*key) {
                Some(at) => (at as *mut f32).write(call.values[index].value),
                None => store(call.id, key64(*key), &call.values[index], sites::FORCED),
            }
        }
    }
}

/// Run `call` through the guard; a fault ends the game, as one inside a native does.
///
/// # Safety
/// On the game's main thread, from the frame tick; the functions checked by `available`.
unsafe fn guarded(image: &Image, call: &mut Call) -> bool {
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the call.
    match unsafe { crate::guard::call(run, (call as *mut Call).cast()) } {
        Ok(()) => true,
        Err(fault) => {
            crate::natives::fault_checked(image, None, before, fault);
            false
        }
    }
}

fn call(image: &Image, id: u32, what: What, functions: [u64; 4]) -> Call {
    Call {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        component_of: image.at(sites::COMPONENT_OF.0),
        functions: functions.map(|offset| if offset == 0 { 0 } else { image.at(offset) }),
        id,
        what,
        values: [Value::default(); 4],
        component: 0,
    }
}

/// The controls of vehicle `id`: steering, throttle, brake, and 1 for the handbrake.
///
/// # Safety
/// As [`guarded`].
pub(super) unsafe fn read(image: &Image, id: u32) -> Option<super::Controls> {
    let functions = [
        sites::STEERING.0,
        sites::THROTTLE.0,
        sites::BRAKE.0,
        sites::HANDBRAKE.0,
    ];
    let mut reading = call(image, id, What::Read, functions);
    // SAFETY: the caller's promise.
    if !unsafe { guarded(image, &mut reading) } || !plausible(reading.component) {
        return None;
    }
    let [steering, throttle, brake, handbrake] = reading.values.map(|value| value.value);
    Some(super::Controls {
        steering,
        throttle,
        brake,
        handbrake: handbrake != 0.0,
    })
}

/// Write `values` (in the order of [`sites::KEYS`]) to vehicle `id`.
///
/// # Safety
/// As [`guarded`].
pub(super) unsafe fn write(image: &Image, id: u32, values: [f32; 4]) -> bool {
    let mut writing = call(image, id, What::Write, [sites::STORE.0, 0, 0, 0]);
    writing.values = values.map(Value::float);
    // SAFETY: the caller's promise.
    let done = unsafe { guarded(image, &mut writing) };
    done && plausible(writing.component)
}

/// The address of the value of `key`'s forced write still waiting on `found`, if there is one;
/// read with the runtime's guarded read.
fn waiting(image: &Image, found: u64, key: u32) -> Option<u64> {
    let count = image
        .read_u32(found + component::WAITING_COUNT)?
        .min(component::MOST_WAITING) as usize;
    let list = image.read_u64(found + component::WAITING)?;
    if count == 0 || !plausible(list) {
        return None;
    }
    let mut entries = vec![0u8; count * component::WAITING_SIZE];
    if !image.read_into(list, &mut entries) {
        return None;
    }
    let at = forced_in(&entries, key64(key))?;
    Some(list + (at + component::VALUE_AT) as u64)
}

/// Where `key`'s forced float write is among the waiting writes `entries`, in bytes.
pub(super) fn forced_in(entries: &[u8], key: u64) -> Option<usize> {
    let (waiting, _) = entries.as_chunks::<{ component::WAITING_SIZE }>();
    waiting
        .iter()
        .position(|entry| {
            entry[..8] == key.to_le_bytes()
                && entry[component::TYPE_AT..component::TYPE_AT + 4] == [0; 4]
                && entry[component::FLAGS_AT..component::FLAGS_AT + 4]
                    == sites::FORCED.to_le_bytes()
        })
        .map(|index| index * component::WAITING_SIZE)
}

/// The gearbox component of vehicle `id` ([`sites::GEARBOX_OF`]); none when it has none.
///
/// # Safety
/// As [`guarded`], with [`sites::GEARBOX_OF`] checked too.
pub(super) unsafe fn gearbox(image: &Image, id: u32) -> Option<u64> {
    let mut finding = call(image, id, What::Find, [0; 4]);
    finding.component_of = image.at(sites::GEARBOX_OF.0);
    // SAFETY: the caller's promise.
    let done = unsafe { guarded(image, &mut finding) };
    (done && HEAP.contains(&finding.component)).then_some(finding.component)
}
