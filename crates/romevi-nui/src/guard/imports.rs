// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Redirecting imports: in every library of the program's folder (the program itself, the
//! GStreamer libraries and plugins; never a system library), each import slot that holds one of
//! Winsock's guarded functions is given the guard's stand-in ([`super::hooks`]).
//!
//! A slot is found by its value, not its name: the loader fills it with the address
//! `GetProcAddress` gives, whether the import is by name, by number, or through a library that
//! forwards to `ws2_32.dll`. The headers walked are the PE format's (`winnt.h`): the DOS header,
//! the 64-bit NT headers, the import directory and its descriptors, and each descriptor's
//! address table (`FirstThunk`), a list of pointers ended by a zero.
use super::hooks::{Hook, hooks};
use std::{
    ffi::c_void,
    sync::atomic::{AtomicUsize, Ordering},
};
use windows::Win32::{
    Foundation::HMODULE,
    System::{
        Diagnostics::Debug::{
            IMAGE_DIRECTORY_ENTRY_IMPORT, IMAGE_NT_HEADERS64, IMAGE_NT_OPTIONAL_HDR64_MAGIC,
        },
        LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW},
        Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect},
        ProcessStatus::K32EnumProcessModules,
        SystemServices::{
            IMAGE_DOS_HEADER, IMAGE_DOS_SIGNATURE, IMAGE_IMPORT_DESCRIPTOR, IMAGE_NT_SIGNATURE,
        },
        Threading::GetCurrentProcess,
    },
};
use windows::core::{PCSTR, w};

/// The longest path Windows gives a module's file, in UTF-16 units (the `\\?\` limit).
const MAX_PATH_UNITS: usize = 32_768;
/// How many modules are asked for at first; more when the process has more.
const MODULES_AT_FIRST: usize = 256;

/// How many modules the process had when the imports were last redirected.
static MODULES_SEEN: AtomicUsize = AtomicUsize::new(0);

/// Look the real functions up and redirect every module of the program's folder. How many
/// slots now lead to the guard.
pub(super) fn install() -> usize {
    let hooks = hooks();
    if !look_up(&hooks) {
        return 0;
    }
    redirect_all(&hooks)
}

/// Redirect again if modules came or went since the last time.
pub(super) fn refresh() {
    let hooks = hooks();
    if hooks[0].real.load(Ordering::Acquire) == 0 {
        return;
    }
    if modules().len() != MODULES_SEEN.load(Ordering::Acquire) {
        redirect_all(&hooks);
    }
}

/// The real functions, from `ws2_32.dll`. Whether `connect` (at least) is there.
fn look_up(hooks: &[Hook]) -> bool {
    // SAFETY: loads (or finds) a system library by name; it is never freed.
    let Ok(winsock) = (unsafe { LoadLibraryW(w!("ws2_32.dll")) }) else {
        return false;
    };
    for hook in hooks {
        // SAFETY: a loaded library and a name ending in a zero.
        let found = unsafe { GetProcAddress(winsock, PCSTR(hook.name.as_ptr().cast())) };
        hook.real.store(
            found.map_or(0, |function| function as usize),
            Ordering::Release,
        );
    }
    hooks[0].real.load(Ordering::Acquire) != 0
}

fn redirect_all(hooks: &[Hook]) -> usize {
    let modules = modules();
    MODULES_SEEN.store(modules.len(), Ordering::Release);
    let Some(folder) = file_name(None).and_then(|program| {
        program
            .rfind(['\\', '/'])
            .map(|end| program[..end].to_owned())
    }) else {
        return 0;
    };
    modules
        .into_iter()
        .filter(|module| {
            file_name(Some(*module)).is_some_and(|path| super::in_folder(&path, &folder))
        })
        // SAFETY: a module of this process, loaded (the list was just taken).
        .map(|module| unsafe { redirect(module.0 as usize, hooks) })
        .sum()
}

/// The modules of this process.
fn modules() -> Vec<HMODULE> {
    let mut modules = vec![HMODULE::default(); MODULES_AT_FIRST];
    loop {
        let room = u32::try_from(modules.len() * size_of::<HMODULE>()).unwrap_or(u32::MAX);
        let mut needed = 0u32;
        // SAFETY: a buffer of `room` bytes and an out pointer of ours.
        let listed = unsafe {
            K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), room, &mut needed)
        };
        if !listed.as_bool() {
            return Vec::new();
        }
        let count = needed as usize / size_of::<HMODULE>();
        if needed <= room {
            modules.truncate(count);
            return modules;
        }
        modules.resize(count, HMODULE::default());
    }
}

/// The file of `module` (`None`: the program), in lower case.
fn file_name(module: Option<HMODULE>) -> Option<String> {
    let mut path = vec![0u16; MAX_PATH_UNITS];
    // SAFETY: a buffer of ours, of the length given.
    let length = unsafe { GetModuleFileNameW(module, &mut path) } as usize;
    (length > 0 && length < path.len())
        .then(|| String::from_utf16_lossy(&path[..length]).to_lowercase())
}

/// Redirect the import slots of the module loaded at `base`. How many lead to the guard.
///
/// # Safety
/// `base` is a module of this process that stays loaded.
unsafe fn redirect(base: usize, hooks: &[Hook]) -> usize {
    // SAFETY: a loaded module starts with its headers, which the loader checked.
    let Some(imports) = (unsafe { import_directory(base) }) else {
        return 0;
    };
    let mut redirected = 0;
    let mut descriptor = (base + imports) as *const IMAGE_IMPORT_DESCRIPTOR;
    // SAFETY: the import directory is a list of descriptors ended by an empty one.
    while let Some(table) = unsafe { address_table(&*descriptor) } {
        let mut slot = (base + table) as *mut usize;
        // SAFETY: an address table is a list of pointers ended by a zero, in the loaded image.
        while unsafe { slot.read_volatile() } != 0 {
            // SAFETY: a slot of the table, read just above.
            redirected += usize::from(unsafe { redirect_slot(slot, hooks) });
            slot = slot.wrapping_add(1);
        }
        descriptor = descriptor.wrapping_add(1);
    }
    redirected
}

/// Where the import directory of the module at `base` starts (an offset from `base`), if it
/// has one and is a 64-bit PE image.
///
/// # Safety
/// `base` is a loaded module.
unsafe fn import_directory(base: usize) -> Option<usize> {
    // SAFETY: a loaded module starts with its DOS header.
    let dos = unsafe { &*(base as *const IMAGE_DOS_HEADER) };
    if dos.e_magic != IMAGE_DOS_SIGNATURE {
        return None;
    }
    let offset = usize::try_from(dos.e_lfanew).ok()?;
    // SAFETY: `e_lfanew` of a loaded image leads to its NT headers.
    let nt = unsafe { &*((base + offset) as *const IMAGE_NT_HEADERS64) };
    if nt.Signature != IMAGE_NT_SIGNATURE
        || nt.OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC
    {
        return None;
    }
    let entry = usize::from(IMAGE_DIRECTORY_ENTRY_IMPORT.0);
    if nt.OptionalHeader.NumberOfRvaAndSizes as usize <= entry {
        return None;
    }
    let directory = nt.OptionalHeader.DataDirectory[entry];
    (directory.VirtualAddress != 0 && directory.Size != 0)
        .then_some(directory.VirtualAddress as usize)
}

/// Where `descriptor`'s address table starts (an offset from the module's base); `None` at the
/// empty descriptor that ends the list.
fn address_table(descriptor: &IMAGE_IMPORT_DESCRIPTOR) -> Option<usize> {
    (descriptor.Name != 0 && descriptor.FirstThunk != 0).then_some(descriptor.FirstThunk as usize)
}

/// Give `slot` the guard's stand-in if it holds a guarded function. Whether it now leads to the
/// guard.
///
/// # Safety
/// `slot` is an import slot of a loaded module.
unsafe fn redirect_slot(slot: *mut usize, hooks: &[Hook]) -> bool {
    // SAFETY: the caller's slot.
    let value = unsafe { slot.read_volatile() };
    let Some(hook) = hooks.iter().find(|hook| {
        value != 0 && (value == hook.real.load(Ordering::Acquire) || value == hook.stand_in)
    }) else {
        return false;
    };
    if value == hook.stand_in {
        return true;
    }
    let mut before = PAGE_PROTECTION_FLAGS::default();
    let place = slot.cast::<c_void>().cast_const();
    // SAFETY: makes the slot's page writable for the write below, then puts it back.
    unsafe {
        if VirtualProtect(place, size_of::<usize>(), PAGE_READWRITE, &mut before).is_err() {
            return false;
        }
        // An aligned pointer-sized store: a thread calling through the slot meanwhile sees the
        // old function or the stand-in, never half of each.
        std::sync::atomic::AtomicUsize::from_ptr(slot).store(hook.stand_in, Ordering::SeqCst);
        let mut written = PAGE_PROTECTION_FLAGS::default();
        let _ = VirtualProtect(place, size_of::<usize>(), before, &mut written);
    }
    true
}
