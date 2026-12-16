// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A runtime module mapped into the process, and its C entry points.

use std::path::Path;

use crate::{ABI_VERSION, Error, NativeBridge};

pub(crate) type AbiVersion = unsafe extern "C" fn() -> u32;
pub(crate) type Create = unsafe extern "C" fn(Option<NativeBridge>) -> u64;
pub(crate) type Submit = unsafe extern "C" fn(u64, *const u8, usize) -> i32;
pub(crate) type Read = unsafe extern "C" fn(u64, *mut u8, usize) -> usize;
pub(crate) type Destroy = unsafe extern "C" fn(u64);

/// Map the runtime module at `path` into the process.
pub(crate) fn open(path: &Path) -> Result<libloading::Library, Error> {
    // SAFETY: the trusted-module boundary. The owner selects a trusted local module (never one
    // a server sent), and its ABI version is checked next, before anything else of it is used.
    let library = unsafe { libloading::Library::new(path) };
    library.map_err(Error::Library)
}

/// The five C entry points of a runtime module, copied out of its symbol table.
pub(crate) struct Entries {
    abi_version: AbiVersion,
    create: Create,
    pub(crate) submit: Submit,
    pub(crate) read: Read,
    pub(crate) destroy: Destroy,
}

impl Entries {
    /// Look each entry point up by its C name; the first one missing fails them all.
    ///
    /// # Safety
    /// Each symbol must have the type `romevi_script.h` declares, and `library` must stay
    /// loaded for as long as the pointers are used.
    pub(crate) unsafe fn find(library: &libloading::Library) -> Result<Self, libloading::Error> {
        /// # Safety
        /// As for [`Entries::find`], for the one symbol `name`.
        unsafe fn pointer<T: Copy>(
            library: &libloading::Library,
            name: &[u8],
        ) -> Result<T, libloading::Error> {
            // SAFETY: the caller vouches for the symbol's type and the library's lifetime.
            unsafe { library.get::<T>(name) }.map(|symbol| *symbol)
        }
        // SAFETY: the caller's guarantees cover each of the five.
        unsafe {
            Ok(Self {
                abi_version: pointer(library, b"romevi_script_abi_version\0")?,
                create: pointer(library, b"romevi_script_create\0")?,
                submit: pointer(library, b"romevi_script_request\0")?,
                read: pointer(library, b"romevi_script_read\0")?,
                destroy: pointer(library, b"romevi_script_destroy\0")?,
            })
        }
    }

    /// A new instance whose natives go through `bridge`: none when the module speaks another
    /// ABI than [`ABI_VERSION`] or refuses to make one (handle 0).
    pub(crate) fn instance(&self, bridge: Option<NativeBridge>) -> Option<u64> {
        // SAFETY: an entry point of the loaded module that takes nothing.
        let version = unsafe { (self.abi_version)() };
        if version != ABI_VERSION {
            return None;
        }
        // SAFETY: the module speaks this ABI; the bridge is the host's own callback, or none.
        Some(unsafe { (self.create)(bridge) }).filter(|&handle| handle != 0)
    }
}
