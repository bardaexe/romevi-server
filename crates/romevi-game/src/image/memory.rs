// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's memory, as ROME VI arranges it for the natives servers run.
//!
//! - **The low 4 GiB.** A number a script gives a native for a one-cell `int`, `Any` or handle
//!   is cut to 32 bits (`romevi_natives`), so read as an address it can only point
//!   below 4 GiB. [`check`] asks Windows, at each call, whether the number points into memory
//!   in use there, and refuses it if so. Anything else (free, or reserved with nothing
//!   committed) faults when a native reads or writes through it, and the call's guard
//!   ([`crate::guard`]) ends that call.
//!
//!   The low 4 GiB are not reserved up front to keep them empty: the game itself allocates
//!   there, and with all of it taken it stopped on an out-of-memory check right after the
//!   framework attached. The check is made on the game's main thread just before the call;
//!   memory another thread commits in between is the one thing it cannot see.
//! - **A call's own memory.** [`Arena`] is the fixed region every native call is laid out in
//!   (`romevi_natives::Scratch`): committed memory that ends at a page nothing may
//!   read or write, so a native that writes past the end faults instead of reaching the
//!   game's memory.

use std::ptr::NonNull;

/// Where a 32-bit number stops.
pub const LOW: u64 = 1 << 32;
/// A page.
const PAGE: usize = 0x1000;

/// One region of memory, as `VirtualQuery` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub base: u64,
    pub size: u64,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    /// Reserved, nothing committed: reading or writing there faults.
    Reserved,
    /// Committed: memory a native could read or write.
    Committed,
}

/// A number a script gave points into memory in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{address:#x} points into memory in use in this game ({size} bytes at {base:#x})")]
pub struct InUse {
    pub address: u64,
    pub base: u64,
    pub size: u64,
}

/// Whether `number`, read as an address, points into memory a native could use: committed
/// memory is, and the number is refused. Free memory and memory reserved with nothing
/// committed are not (reading or writing there faults).
pub fn check(number: u32) -> Result<(), InUse> {
    imp::check(u64::from(number))
}

/// The committed memory `address` is in, if it is in any.
pub fn committed(address: u64) -> Option<Region> {
    imp::committed(address)
}

/// Whether the byte at `address` is in committed memory the game may write (read-write, or
/// copy-on-write, executable or not), so a write there cannot fault.
pub fn writable(address: u64) -> bool {
    imp::writable(address)
}

/// The fixed memory of native calls: `size` bytes, readable and writable, right before a page
/// nothing may read or write.
pub struct Arena {
    base: NonNull<u8>,
    size: usize,
    #[cfg(not(windows))]
    _owned: Box<[u128]>,
}

impl Arena {
    /// `size` is rounded up to whole pages.
    pub fn new(size: usize) -> std::io::Result<Self> {
        imp::arena(size.max(1).next_multiple_of(PAGE))
    }

    /// Aligned to a page.
    pub fn base(&self) -> NonNull<u8> {
        self.base
    }

    pub fn size(&self) -> usize {
        self.size
    }
}

#[cfg(windows)]
mod imp {
    use super::{Arena, InUse, PAGE, Region, State};
    use std::ffi::c_void;
    use std::ptr::NonNull;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_FREE: u32 = 0x1_0000;
    const MEM_RELEASE: u32 = 0x8000;
    const MEM_TOP_DOWN: u32 = 0x10_0000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_READWRITE: u32 = 0x04;

    #[repr(C)]
    struct BasicInformation {
        base: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition: u16,
        size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualQuery(
            address: *const c_void,
            info: *mut BasicInformation,
            length: usize,
        ) -> usize;
        fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
        fn VirtualFree(address: *mut c_void, size: usize, kind: u32) -> i32;
    }

    fn query(address: u64) -> Option<Region> {
        let mut info = std::mem::MaybeUninit::<BasicInformation>::zeroed();
        // SAFETY: `info` is as large as the call is told; any address may be asked about.
        let written = unsafe {
            VirtualQuery(
                address as usize as *const c_void,
                info.as_mut_ptr(),
                size_of::<BasicInformation>(),
            )
        };
        if written == 0 {
            return None;
        }
        // SAFETY: the call filled it.
        let info = unsafe { info.assume_init() };
        Some(Region {
            base: info.base as u64,
            size: info.size as u64,
            state: match info.state {
                MEM_FREE => State::Free,
                MEM_RESERVE => State::Reserved,
                MEM_COMMIT => State::Committed,
                _ => State::Reserved,
            },
        })
    }

    /// Read-write, copy-on-write, and their executable forms; no guard page.
    const WRITABLE: [u32; 4] = [0x04, 0x08, 0x40, 0x80];
    /// A page protection's base value, without its modifiers (`PAGE_GUARD`, `PAGE_NOCACHE`,
    /// `PAGE_WRITECOMBINE`).
    const PROTECTION_BASE: u32 = 0xFF;
    const PAGE_GUARD: u32 = 0x100;

    pub fn writable(address: u64) -> bool {
        let mut info = std::mem::MaybeUninit::<BasicInformation>::zeroed();
        // SAFETY: as in `query`.
        let written = unsafe {
            VirtualQuery(
                address as usize as *const c_void,
                info.as_mut_ptr(),
                size_of::<BasicInformation>(),
            )
        };
        if written == 0 {
            return false;
        }
        // SAFETY: the call filled it.
        let info = unsafe { info.assume_init() };
        info.state == MEM_COMMIT
            && info.protect & PAGE_GUARD == 0
            && WRITABLE.contains(&(info.protect & PROTECTION_BASE))
    }

    pub fn committed(address: u64) -> Option<Region> {
        query(address).filter(|region| region.state == State::Committed)
    }

    pub fn check(address: u64) -> Result<(), InUse> {
        match committed(address) {
            Some(region) => Err(InUse {
                address,
                base: region.base,
                size: region.size,
            }),
            None => Ok(()),
        }
    }

    pub fn arena(size: usize) -> std::io::Result<Arena> {
        // SAFETY: a new reservation anywhere (high, away from the low 4 GiB), then the
        // commit of its first `size` bytes; the page after them stays reserved, no-access.
        unsafe {
            let base = VirtualAlloc(
                std::ptr::null_mut(),
                size + PAGE,
                MEM_RESERVE | MEM_TOP_DOWN,
                PAGE_NOACCESS,
            );
            if base.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            if VirtualAlloc(base, size, MEM_COMMIT, PAGE_READWRITE).is_null() {
                let error = std::io::Error::last_os_error();
                VirtualFree(base, 0, MEM_RELEASE);
                return Err(error);
            }
            Ok(Arena {
                base: NonNull::new_unchecked(base.cast()),
                size,
            })
        }
    }

    impl Drop for Arena {
        fn drop(&mut self) {
            // SAFETY: the reservation `arena` made, released whole.
            unsafe { VirtualFree(self.base.as_ptr().cast(), 0, MEM_RELEASE) };
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Arena, InUse, Region};
    use std::ptr::NonNull;

    pub fn committed(_: u64) -> Option<Region> {
        None
    }

    pub fn check(_: u64) -> Result<(), InUse> {
        Ok(())
    }

    pub fn writable(_: u64) -> bool {
        false
    }

    /// No guard page here: the framework runs on Windows (or Wine); this is for tests.
    pub fn arena(size: usize) -> std::io::Result<Arena> {
        let mut owned = vec![0u128; size.div_ceil(16)].into_boxed_slice();
        let base = NonNull::from(&mut owned[0]).cast::<u8>();
        Ok(Arena {
            base,
            size,
            _owned: owned,
        })
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::ffi::c_void;

    unsafe extern "C" fn writes(argument: *mut c_void) {
        // SAFETY: the test passes either a live u64 or an address nothing may touch.
        unsafe { argument.cast::<u64>().write_volatile(7) };
    }

    #[test]
    fn an_arena_ends_at_a_page_nothing_may_touch() {
        let arena = Arena::new(100).unwrap();
        assert_eq!(arena.size(), PAGE);
        let base = arena.base().as_ptr();
        assert_eq!(base as usize % PAGE, 0);
        // Its last cell is the call's; the next is the guard page, and writing there faults
        // inside the call's guard instead of reaching anything else.
        // SAFETY: inside the arena.
        let last = unsafe { base.add(arena.size() - 8) };
        // SAFETY: `writes` gets a live, aligned u64.
        assert_eq!(unsafe { crate::guard::call(writes, last.cast()) }, Ok(()));
        // SAFETY: the fault is the point.
        let past = unsafe { base.add(arena.size()) };
        let fault = unsafe { crate::guard::call(writes, past.cast()) }.unwrap_err();
        assert_eq!(fault.code, 0xC000_0005);
        // The guard page is no address a script's number can reach: it is above 4 GiB.
        assert!(past as u64 >= LOW, "{past:p}");
    }

    #[test]
    fn only_committed_writable_memory_is_writable() {
        let arena = Arena::new(100).unwrap();
        let base = arena.base().as_ptr() as u64;
        assert!(writable(base));
        assert!(!writable(base + arena.size() as u64), "the guard page");
        assert!(!writable(0x10), "nothing is there");
        // The code of this test is not writable.
        let code = only_committed_writable_memory_is_writable as *const () as u64;
        assert!(!writable(code));
    }

    #[test]
    fn a_number_that_points_at_mapped_memory_is_refused() {
        // Windows maps the shared user data page at 0x7FFE0000 in every process.
        let error = check(0x7FFE_0000).unwrap_err();
        assert_eq!(error.address, 0x7FFE_0000);
        assert!(error.to_string().contains("in use"), "{error}");
        // Numbers in the first 64 KiB never point at anything.
        for small in [0, 1, 100, 0xFFFF] {
            assert_eq!(check(small), Ok(()));
        }
    }
}
