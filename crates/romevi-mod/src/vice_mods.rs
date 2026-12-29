// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the Vice Mods loader asks a mod it loads (its C ABI, version 1). ROME VI starts itself when it is
//! loaded, so there is nothing left to do here but to say who it is.

use std::ffi::{c_char, c_void};

/// The version of the loader's ABI.
const ABI: u32 = 1;
/// It stays until the process ends.
const PROCESS_LIFETIME: u32 = 1;
const OK: i32 = 0;

/// `Vm6ModDescriptorV1`.
#[repr(C)]
pub struct Descriptor {
    size: u32,
    abi: u32,
    name: *const c_char,
    version: *const c_char,
    required_capabilities: u64,
    flags: u32,
    reserved: u32,
    on_load: extern "C" fn(*const c_void) -> i32,
    on_frame: Option<extern "C" fn(*const c_void)>,
    on_unload: Option<extern "C" fn()>,
}

const _: () = assert!(size_of::<Descriptor>() == 64);

// SAFETY: it points at constants only.
unsafe impl Sync for Descriptor {}

static ROME_VI: Descriptor = Descriptor {
    size: size_of::<Descriptor>() as u32,
    abi: ABI,
    name: c"ROME VI".as_ptr(),
    version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(),
    required_capabilities: 0,
    flags: PROCESS_LIFETIME,
    reserved: 0,
    on_load,
    on_frame: None,
    on_unload: None,
};

extern "C" fn on_load(_: *const c_void) -> i32 {
    OK
}

/// The loader's question; null for an ABI this is not made for.
#[unsafe(no_mangle)]
pub extern "C" fn vm6_mod_query(abi: u32) -> *const Descriptor {
    match abi {
        ABI => &raw const ROME_VI,
        _ => std::ptr::null(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_answers_the_abi_it_knows_and_no_other() {
        assert!(vm6_mod_query(ABI + 1).is_null());
        // SAFETY: the constant above.
        let told = unsafe { &*vm6_mod_query(ABI) };
        assert_eq!(
            (told.size, told.abi, told.flags),
            (64, ABI, PROCESS_LIFETIME)
        );
        assert_eq!((told.on_load)(std::ptr::null()), OK);
    }
}
