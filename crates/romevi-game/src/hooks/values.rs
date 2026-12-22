// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An entity's script value and its address, each found through the game's own code.

use super::sites;
use crate::image::{HEAP, Image};

#[repr(C)]
struct Lookup {
    function: u64,
    value: [u64; 2],
    result: u64,
}

unsafe extern "C" fn lookup(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Lookup` on `entity_address`'s stack, its function the game's.
    unsafe {
        let call = &mut *argument.cast::<Lookup>();
        let function: unsafe extern "C" fn(*const u64) -> u64 =
            std::mem::transmute(call.function as usize);
        call.result = function(call.value.as_ptr());
    }
}

/// The address of the entity a script entity value names (the 16 bytes natives take, low half
/// first), through the game's own lookup; `None` when it names nothing. Compare it with what the
/// hooks report, and give it to [`Policy::add_stand_in`](super::Policy::add_stand_in).
///
/// # Safety
/// On the game's main thread, from the frame tick (the lookup takes the game's entity lock).
pub unsafe fn entity_address(image: &Image, value: u128) -> Option<u64> {
    let mut call = Lookup {
        function: image.at(sites::ENTITY_FROM_VALUE),
        value: [value as u64, (value >> 64) as u64],
        result: 0,
    };
    // SAFETY: the caller's promise; `call` lives on this frame through the call, and a fault in
    // the game's lookup ends it through the guard.
    unsafe { crate::guard::call(lookup, (&raw mut call).cast()) }.ok()?;
    HEAP.contains(&call.result).then_some(call.result)
}

struct ValueOf {
    lock: u64,
    acquire: u64,
    release: u64,
    function: u64,
    entity: u64,
    out: [u64; 2],
}

unsafe extern "C" fn value_of(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `ValueOf` on `entity_value`'s stack, its functions the game's.
    unsafe {
        let call = &mut *argument.cast::<ValueOf>();
        let lock: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let unlock: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        let function: unsafe extern "C" fn(u64, *mut u64, u32) =
            std::mem::transmute(call.function as usize);
        lock(call.lock);
        function(call.entity, call.out.as_mut_ptr(), 2);
        unlock(call.lock);
    }
}

/// The script value (the 16 bytes natives take, low half first) of the entity at `address`,
/// made if it has none yet, the way the game's own natives give one (`GET_CLOSEST_VEHICLE`'s
/// worker calls `+0x1FBBAC0(vehicle, out, 2)` at `+0x4AB3878`, `GET_PED_IN_VEHICLE_SEAT`'s
/// `+0x2A6520(ped, out, 2)`, `GET_CLOSEST_OBJECT_OF_TYPE`'s the same for an object), under the
/// game's native lock as they are. `kind` is the entity's (`crate::pools::VEHICLE`, `PED` or
/// `crate::map_objects::OBJECT`). Kept only when it names the same entity back
/// ([`entity_address`]).
///
/// # Safety
/// As [`entity_address`]; `address` is a live entity of `kind` (a census found it this frame).
pub unsafe fn entity_value(image: &Image, address: u64, kind: u8) -> Option<u128> {
    let function = match kind {
        crate::pools::VEHICLE => sites::VEHICLE_VALUE,
        crate::pools::PED => sites::PED_VALUE,
        crate::map_objects::OBJECT => sites::OBJECT_VALUE,
        _ => return None,
    };
    let mut call = ValueOf {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        function: image.at(function),
        entity: address,
        out: [0; 2],
    };
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the call. A fault ends
    // the call through the guard, and then the game: it faulted holding the native lock.
    if let Err(fault) = unsafe { crate::guard::call(value_of, (&raw mut call).cast()) } {
        crate::natives::fault_checked(image, None, before, fault);
        return None;
    }
    let value = u128::from(call.out[0]) | u128::from(call.out[1]) << 64;
    // SAFETY: the caller's promise.
    (value != 0 && unsafe { entity_address(image, value) } == Some(address)).then_some(value)
}
