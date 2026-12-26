// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The three places in Windows' spatial sound classes a recording stands in ([`super::pass`]): found,
//! checked, changed when a recording with sound starts and put back at its end. In single player,
//! and on a server while nothing records, nothing of this is touched.
//!
//! The classes are found on a stream of our own, made for a moment and never started: their method
//! tables are the classes', the same for every stream of the process. No address of the title's is
//! needed, and no byte of the title's or of a runtime's is changed.
//!
//! A runtime may have its own function in the same places. Ours goes in only where the function that
//! stands there is Windows' own or the runtime's (the game's main program), and calls it; anything
//! else leaves the sound out. Each place is changed by one compare-and-swap, so a function somebody
//! puts there at the same moment is never lost. One that is not ours at the end was changed over
//! ours: ours then stays, only passes on, and that place is never changed again.

use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::Audio::{
    ISpatialAudioObjectBase_Vtbl, ISpatialAudioObjectRenderStreamBase_Vtbl,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW, GetModuleHandleW,
};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_PROTECTION_FLAGS, PAGE_READWRITE,
    VirtualProtect, VirtualQuery,
};
use windows::core::PCWSTR;

use super::pass::{BEGIN, BEGINS, CLASSES, END, ENDS, GET_BUFFER, GET_BUFFERS, Method};
use super::probe::{self, Tables};

/// The bytes of a place: one address.
const PLACE: usize = size_of::<usize>();
/// Where the methods are in their classes' tables (`spatialaudioclient.h`).
const BEGIN_AT: usize = offset_of!(
    ISpatialAudioObjectRenderStreamBase_Vtbl,
    BeginUpdatingAudioObjects
);
const END_AT: usize = offset_of!(
    ISpatialAudioObjectRenderStreamBase_Vtbl,
    EndUpdatingAudioObjects
);
const GET_BUFFER_AT: usize = offset_of!(ISpatialAudioObjectBase_Vtbl, GetBuffer);

/// Which of the three methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    GetBuffer,
    Begin,
    End,
}

impl Which {
    fn method(self) -> &'static Method {
        match self {
            Which::GetBuffer => &GET_BUFFER,
            Which::Begin => &BEGIN,
            Which::End => &END,
        }
    }

    /// Our function for class `class`.
    fn ours(self, class: usize) -> usize {
        match self {
            Which::GetBuffer => GET_BUFFERS[class] as usize,
            Which::Begin => BEGINS[class] as usize,
            Which::End => ENDS[class] as usize,
        }
    }
}

/// What this run of the game knows of the places it ever changed.
struct Known {
    /// Each method's places, by class.
    places: [Vec<usize>; 3],
    /// Those where ours had to stay under another's.
    stayed: Vec<usize>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    places: [const { Vec::new() }; 3],
    stayed: Vec::new(),
});

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A place that holds ours.
#[derive(Clone, Copy, Debug)]
struct Changed {
    which: Which,
    class: usize,
    place: usize,
}

/// The places changed for a recording, put back when it goes.
#[derive(Debug, Default)]
pub(super) struct Slots(Vec<Changed>);

impl Slots {
    /// Ours in every place of the classes found now. COM is started on this thread.
    pub(super) fn change() -> Result<Self, String> {
        let mut slots = Self::default();
        slots.look_again()?;
        Ok(slots)
    }

    /// The classes are looked for once more, and those not changed yet are.
    pub(super) fn look_again(&mut self) -> Result<(), String> {
        self.change_in(probe::tables()?)
    }

    /// The same for the classes with `tables`. When one place cannot be changed, those changed for
    /// this class before it are put back.
    fn change_in(&mut self, tables: Tables) -> Result<(), String> {
        pin()?;
        let before = self.0.len();
        // The buffers' first, a pass's end last: no pass is seen without its buffers.
        for (which, place) in [
            (Which::GetBuffer, tables.object + GET_BUFFER_AT),
            (Which::Begin, tables.stream + BEGIN_AT),
            (Which::End, tables.stream + END_AT),
        ] {
            if self.0.iter().any(|changed| changed.place == place) {
                continue;
            }
            match change(which, place) {
                Ok(changed) => self.0.extend(changed),
                Err(why) => {
                    self.0.drain(before..).rev().for_each(put_back);
                    return Err(why);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Slots {
    fn drop(&mut self) {
        self.0.drain(..).rev().for_each(put_back);
    }
}

/// Ours into `place`. None when it is there already, under another's function that stays.
fn change(which: Which, place: usize) -> Result<Option<Changed>, String> {
    let mut known = known();
    if known.stayed.contains(&place) {
        return Ok(None);
    }
    let places = &mut known.places[which as usize];
    let class = match places.iter().position(|known| *known == place) {
        Some(class) => class,
        None if places.len() < CLASSES => {
            places.push(place);
            places.len() - 1
        }
        None => return Err("Windows has more sound classes than expected".to_owned()),
    };
    let changed = Changed {
        which,
        class,
        place,
    };
    let ours = which.ours(class);
    let present = checked(place, ours)?;
    if present == ours {
        // Somebody who had replaced ours put it back.
        return Ok(Some(changed));
    }
    let method = which.method();
    let _ = method.first[class].compare_exchange(0, present, Ordering::AcqRel, Ordering::Acquire);
    method.next[class].store(present, Ordering::Release);
    if swap(place, present, ours) {
        Ok(Some(changed))
    } else {
        Err("a sound function of Windows could not be changed".to_owned())
    }
}

/// What stood in `changed`'s place goes back, if ours still is there.
fn put_back(changed: Changed) {
    let Changed {
        which,
        class,
        place,
    } = changed;
    let before = which.method().next[class].load(Ordering::Acquire);
    if !swap(place, which.ours(class), before) {
        tracing::info!("capture: {which:?} was changed by something else: ours stays under it");
        known().stayed.push(place);
    }
}

/// The function in `place`, if the place lies in a loaded module and the function is that module's,
/// the game's main program's, or ours.
fn checked(place: usize, ours: usize) -> Result<usize, String> {
    let odd = |what: &str| format!("Windows' sound classes are not as expected ({what})");
    if !place.is_multiple_of(PLACE) || image(place).is_none() {
        return Err(odd("their table"));
    }
    // SAFETY: an aligned address inside a loaded module, read as one address.
    let present = unsafe { AtomicUsize::from_ptr(place as *mut usize) }.load(Ordering::Acquire);
    if present == ours {
        return Ok(present);
    }
    let runs = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    if image(present).is_none_or(|protection| protection.0 & runs.0 == 0) {
        return Err(odd("a function outside every module"));
    }
    // SAFETY: a plain question.
    let program = unsafe { GetModuleHandleW(None) }.ok();
    let (home, target) = (module(place), module(present));
    if target.is_none() || (target != home && target != program) {
        return Err(odd("another mod's function"));
    }
    Ok(present)
}

/// The protection of `address`'s pages, if they are a loaded module's.
fn image(address: usize) -> Option<PAGE_PROTECTION_FLAGS> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    let size = size_of::<MEMORY_BASIC_INFORMATION>();
    // SAFETY: a question about an address, answered in `info`, which is as large as said.
    let told = unsafe { VirtualQuery(Some(address as *const c_void), &mut info, size) };
    (told != 0 && info.State == MEM_COMMIT && info.Type == MEM_IMAGE).then_some(info.Protect)
}

/// The module `address` lies in.
fn module(address: usize) -> Option<HMODULE> {
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut found = HMODULE::default();
    // SAFETY: an address looked up; its module's count stays as it is.
    unsafe { GetModuleHandleExW(flags, PCWSTR(address as *const u16), &mut found) }.ok()?;
    Some(found)
}

/// This framework stays loaded for good: its functions may be called from now on.
fn pin() -> Result<(), String> {
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN;
    let mut found = HMODULE::default();
    let here = PCWSTR(ENDS[0] as usize as *const u16);
    // SAFETY: an address of this module's.
    unsafe { GetModuleHandleExW(flags, here, &mut found) }.map_err(|error| error.message())
}

/// `new` into `place` if it holds `old`, whatever its pages allow: whether it did.
fn swap(place: usize, old: usize, new: usize) -> bool {
    let at = place as *const c_void;
    let mut before = PAGE_PROTECTION_FLAGS::default();
    let mut unused = PAGE_PROTECTION_FLAGS::default();
    // SAFETY: a place `checked` found inside a loaded module: its pages may be written for the
    // moment of one swap, which every reader sees whole.
    unsafe {
        if VirtualProtect(at, PLACE, PAGE_READWRITE, &mut before).is_err() {
            return false;
        }
        let done = AtomicUsize::from_ptr(place as *mut usize)
            .compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire)
            .is_ok();
        let _ = VirtualProtect(at, PLACE, before, &mut unused);
        done
    }
}

#[cfg(test)]
#[path = "slots_tests.rs"]
pub(super) mod tests;
