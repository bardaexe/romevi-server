//! The game's memory, as ROME VI arranges it for the natives servers run.
//!
//! - **The low 4 GiB.** A number a script gives a native for a one-cell `int`, `Any` or handle
//!   is cut to 32 bits (`romevi_session::natives`), so read as an address it can only point
//!   below 4 GiB. When the framework starts, [`reserve_low`] reserves every free region there,
//!   no-access, for good: nothing the game or Windows maps later lands where a script's number
//!   can point. What was mapped there before (much is, under Wine) cannot be taken back, so
//!   [`check`] refuses a number that points into it. A native that reads or writes through
//!   a number then faults, and the call's guard ([`crate::guard`]) ends that call.
//! - **A call's own memory.** [`Arena`] is the fixed region every native call is laid out in
//!   (`romevi_session::natives::Scratch`): committed memory that ends at a page nothing may
//!   read or write, so a native that writes past the end faults instead of reaching the
//!   game's memory.

use std::ptr::NonNull;

/// Where a 32-bit number stops.
pub const LOW: u64 = 1 << 32;
/// Windows maps and reserves in steps of this, from a boundary of it.
const GRANULE: u64 = 0x1_0000;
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

/// What [`reserve_low`] did, for the log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reservation {
    /// Regions reserved, and their bytes.
    pub regions: usize,
    pub bytes: u64,
    /// Regions below 4 GiB with memory committed before the framework started: a script's
    /// number that points into one is refused.
    pub in_use: Vec<Region>,
    /// Regions another component had reserved without committing: left as they are.
    pub held: Vec<Region>,
    /// Free regions that could not be reserved (taken between the look and the reservation).
    pub failed: usize,
    /// Whether this platform reserves anything at all.
    pub supported: bool,
}

impl std::fmt::Display for Reservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.supported {
            return f.write_str("the low 4 GiB are not reserved on this platform");
        }
        let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
        let sum = |regions: &[Region]| regions.iter().map(|r| r.size).sum::<u64>();
        write!(
            f,
            "reserved {:.1} MiB below 4 GiB in {} regions, no-access; {:.1} MiB in {} regions \
             was already in use there, {:.1} MiB in {} regions reserved by others",
            mib(self.bytes),
            self.regions,
            mib(sum(&self.in_use)),
            self.in_use.len(),
            mib(sum(&self.held)),
            self.held.len(),
        )?;
        if self.failed > 0 {
            write!(f, "; {} free regions could not be reserved", self.failed)?;
        }
        Ok(())
    }
}

/// A number a script gave points into memory in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{address:#x} points into memory in use in this game ({size} bytes at {base:#x})")]
pub struct InUse {
    pub address: u64,
    pub base: u64,
    pub size: u64,
}

/// Reserve every free region below 4 GiB, no-access. Once, when the framework starts; again
/// it only takes what was freed since.
pub fn reserve_low() -> Reservation {
    imp::reserve_low()
}

/// Whether `number`, read as an address, points into memory a native could use. Ours (the
/// reservation) and free memory are not: free memory is reserved on the spot. Committed
/// memory is, and the number is refused.
pub fn check(number: u32) -> Result<(), InUse> {
    imp::check(u64::from(number))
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
    use super::{Arena, GRANULE, InUse, LOW, PAGE, Region, Reservation, State};
    use std::ffi::c_void;
    use std::ptr::NonNull;
    use std::sync::RwLock;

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

    /// The regions reserved here, sorted by base: a number inside one needs no question.
    static OURS: RwLock<Vec<(u64, u64)>> = RwLock::new(Vec::new());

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

    /// Reserve what of the free region `region` (below 4 GiB, from 64 KiB) can be reserved:
    /// from its first boundary of 64 KiB to its last. What is left at either end can never
    /// be the start of a mapping. The bytes reserved, or `None` if the system refused.
    fn take(region: Region) -> Option<u64> {
        let start = region.base.next_multiple_of(GRANULE).max(GRANULE);
        let end = (region.base + region.size).min(LOW) / GRANULE * GRANULE;
        if end <= start {
            return Some(0);
        }
        // SAFETY: a reservation at a fixed address inside a region that was free; the system
        // refuses it if that is no longer so. Address 0 is never passed (`start` >= 64 KiB).
        let reserved = unsafe {
            VirtualAlloc(
                start as usize as *mut c_void,
                (end - start) as usize,
                MEM_RESERVE,
                PAGE_NOACCESS,
            )
        };
        if reserved as u64 != start {
            return None;
        }
        if let Ok(mut ours) = OURS.write() {
            let at = ours.partition_point(|(base, _)| *base < start);
            ours.insert(at, (start, end));
        }
        Some(end - start)
    }

    fn ours(address: u64) -> bool {
        let Ok(ours) = OURS.read() else {
            return false;
        };
        let at = ours.partition_point(|(base, _)| *base <= address);
        at > 0 && address < ours[at - 1].1
    }

    pub fn reserve_low() -> Reservation {
        let mut done = Reservation {
            supported: true,
            ..Reservation::default()
        };
        let mut address = GRANULE;
        while address < LOW {
            let Some(region) = query(address) else {
                break;
            };
            let end = (region.base + region.size).clamp(address + 1, LOW);
            let clipped = Region {
                base: address,
                size: end - address,
                state: region.state,
            };
            match region.state {
                State::Free => match take(clipped) {
                    Some(0) => {}
                    Some(bytes) => {
                        done.regions += 1;
                        done.bytes += bytes;
                    }
                    None => done.failed += 1,
                },
                State::Reserved if ours(address) => {}
                State::Reserved => done.held.push(clipped),
                State::Committed => done.in_use.push(clipped),
            }
            address = end;
        }
        done
    }

    pub fn check(address: u64) -> Result<(), InUse> {
        if ours(address) {
            return Ok(());
        }
        let Some(region) = query(address) else {
            return Ok(());
        };
        match region.state {
            State::Committed => Err(InUse {
                address,
                base: region.base,
                size: region.size,
            }),
            // Freed since the framework started: reserved now, before anything lands there.
            State::Free => {
                let _ = take(region);
                Ok(())
            }
            State::Reserved => Ok(()),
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
    use super::{Arena, InUse, Reservation};
    use std::ptr::NonNull;

    pub fn reserve_low() -> Reservation {
        Reservation::default()
    }

    pub fn check(_: u64) -> Result<(), InUse> {
        Ok(())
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
