// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit e0d4e3d2:
// `mods/sixm-host/src/runtime/title_fault.rs` (the fault's place, bytes and offsets, the match
// and the way out, and their tests). Changed by the ROME VI contributors, 2026: the title's
// bytes are checked once when the guard goes in, through the reader the other guards use; the
// registers are read from the context by their offsets; the result is an `Outcome` the
// framework logs; no switch, no count and no logging thread.

//! The one fault of the title that a stub cannot guard: a read through a pointer that is not
//! null but points at nothing.
//!
//! The title resets a target-scan buffer of the player's ped (the function at title+0x9B2AA0).
//! The buffer's list pointer (+18h) is sometimes a slot that was reserved and never committed,
//! and the reset's first use of it, the virtual call's `mov rax,[rcx]` at title+0x9B2AEA,
//! faults on the read:
//!
//! ```text
//! 9B2AE1  48 8B 4E 18     mov  rcx,[rsi+18h]   ; the list (rsi: the buffer)
//! 9B2AE5  48 85 C9        test rcx,rcx
//! 9B2AE8  74 25           jz   9B2B0F
//! 9B2AEA  48 8B 01        mov  rax,[rcx]       ; the fault
//! 9B2AED  FF 50 30        call [rax+30h]
//! ...                                          ; flag +37h cleared, the list deleted and cleared
//! 9B2B0F  48 B8 ..        mov  rax,imm64       ; where a buffer with no list goes
//! ```
//!
//! A vectored exception handler, last in line so the runtime's own handlers decide first what
//! is theirs, takes that exact fault only: a read at title+0x9B2AEA of the address in rcx, with
//! rcx still the buffer's list. It clears the list (the slot is left as it is) and the flag as
//! the skipped block would, and goes on at title+0x9B2B0F, where the `jz` goes when there is no
//! list. That tail reads only rsi (the buffer) and rsp, both as on the `jz`'s way; rax and rcx
//! it sets itself. Any other fault goes on untouched. The handler is the framework's own code,
//! like the natives' guard's (`crate::guard`), so it stays only while the framework is loaded;
//! it is registered once per load. Whether the game then keeps running where
//! it crashed before can only be seen in the game.

use super::place::{NOT_EXPECTED, NOT_READABLE, Outcome, code};

/// Where the reset loads the buffer's list and calls through it (title RVA).
pub(super) const LEAD_AT: usize = 0x9B_2AE1;
/// `mov rcx,[rsi+18h]; test rcx,rcx; jz +25h; mov rax,[rcx]; call [rax+30h]`: this build's.
pub(super) const LEAD_BYTES: [u8; 15] = [
    0x48, 0x8B, 0x4E, 0x18, // mov rcx,[rsi+18h]
    0x48, 0x85, 0xC9, // test rcx,rcx
    0x74, 0x25, // jz the tail
    0x48, 0x8B, 0x01, // mov rax,[rcx]
    0xFF, 0x50, 0x30, // call [rax+30h]
];
/// Where the `jz` goes when the buffer has no list (title RVA).
pub(super) const RESUME_AT: usize = 0x9B_2B0F;
/// `mov rax,imm64`'s opcode, the tail's first instruction.
pub(super) const RESUME_BYTES: [u8; 2] = [0x48, 0xB8];

/// Telling the one fault from every other: what the handler needs, and the tests.
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod fault {
    /// The faulting `mov rax,[rcx]` (title RVA): [`super::LEAD_BYTES`]' fourth instruction.
    pub(super) const FAULT_AT: usize = 0x9B_2AEA;
    /// The buffer's list pointer.
    pub(super) const LIST: u64 = 0x18;

    /// The `ExceptionInformation[0]` of an access violation that was a read.
    pub(super) const READ: usize = 0;

    /// A fault as the handler sees it: the record's code and parameters, and the faulting thread's
    /// registers this guard looks at.
    pub(super) struct Fault<'a> {
        pub code: u32,
        /// `ExceptionInformation[..NumberParameters]`: for an access violation, [0] is the kind
        /// ([`READ`]) and [1] the address.
        pub params: &'a [usize],
        pub rip: u64,
        pub rcx: u64,
        pub rsi: u64,
    }

    /// The buffer (rsi) when this is exactly the title's bad target-scan list: a read fault at
    /// title+[`FAULT_AT`] of the address in rcx, with rcx still the buffer's list. `base` is the
    /// title's; `read` reads 8 bytes (`None` when it can't).
    pub(super) fn buffer(
        base: u64,
        fault: &Fault,
        read: impl Fn(u64) -> Option<u64>,
    ) -> Option<u64> {
        let access_violation = crate::guard::exception::ACCESS_VIOLATION;
        if base == 0 || fault.code != access_violation || fault.rcx == 0 {
            return None;
        }
        let [kind, address, ..] = fault.params else {
            return None;
        };
        if *kind != READ || *address as u64 != fault.rcx || fault.rip != base + FAULT_AT as u64 {
            return None;
        }
        (read(fault.rsi + LIST)? == fault.rcx).then_some(fault.rsi)
    }
}

/// Puts the guard in for the title at `base`, if this build's code is where it expects: the
/// handler is registered once per load of the framework. `read` reads the title's code.
pub fn install(base: usize, read: super::patch::Read<'_>) -> Outcome {
    let lead = code(read, base + LEAD_AT, LEAD_BYTES.len());
    let tail = code(read, base + RESUME_AT, RESUME_BYTES.len());
    if lead.is_empty() || tail.is_empty() {
        return Outcome::Skipped(NOT_READABLE);
    }
    if lead != LEAD_BYTES || tail != RESUME_BYTES {
        return Outcome::Skipped(NOT_EXPECTED);
    }
    handler::register(base)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod handler {
    use super::fault::{Fault, LIST, buffer};
    use super::{Outcome, RESUME_AT};
    use crate::guard::handler::{
        AddVectoredExceptionHandler, CONTINUE_EXECUTION, CONTINUE_SEARCH, ExceptionPointers,
        MOST_PARAMETERS, RCX, RIP, RSI,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The buffer's flag the skipped block clears (a byte).
    const ACTIVE: u64 = 0x37;
    /// Why the guard is not in when the system would not take the handler.
    const NOT_REGISTERED: &str = "the system did not take the handler";

    /// The title's base the handler compares against; 0 until it is registered.
    static BASE: AtomicUsize = AtomicUsize::new(0);

    /// Registers the handler, once for the process.
    pub(super) fn register(base: usize) -> Outcome {
        if BASE.load(Ordering::Acquire) != 0 {
            return Outcome::AlreadyIn;
        }
        BASE.store(base, Ordering::Release);
        // Last in line: the runtime's own handlers decide first what is theirs.
        // SAFETY: the handler is a static function that lives as long as the program, and acts
        // only on the one fault it matches exactly.
        let handle = unsafe { AddVectoredExceptionHandler(0, on_fault) };
        if handle.is_null() {
            BASE.store(0, Ordering::Release);
            return Outcome::Skipped(NOT_REGISTERED);
        }
        Outcome::In
    }

    unsafe extern "system" fn on_fault(pointers: *mut ExceptionPointers) -> i32 {
        let base = BASE.load(Ordering::Acquire) as u64;
        if pointers.is_null() || base == 0 {
            return CONTINUE_SEARCH;
        }
        // SAFETY: the system passes the exception being dispatched and the faulting thread's
        // context, valid for this call, on that thread. The buffer's list was read by the
        // instruction before the fault, and is written only once the fault is matched exactly.
        unsafe {
            let record = &*(*pointers).record;
            let context = (*pointers).context;
            let register = |at: usize| context.add(at).cast::<u64>().read_unaligned();
            let count = (record.parameters as usize).min(MOST_PARAMETERS);
            let fault = Fault {
                code: record.code,
                params: &record.information[..count],
                rip: register(RIP),
                rcx: register(RCX),
                rsi: register(RSI),
            };
            let read = |at: u64| Some((at as *const u64).read_unaligned());
            let Some(buffer) = buffer(base, &fault, read) else {
                return CONTINUE_SEARCH;
            };
            ((buffer + LIST) as *mut u64).write_volatile(0);
            ((buffer + ACTIVE) as *mut u8).write_volatile(0);
            context
                .add(RIP)
                .cast::<u64>()
                .write_unaligned(base + RESUME_AT as u64);
        }
        CONTINUE_EXECUTION
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod handler {
    use super::Outcome;

    /// Why the guard is not in off the game's system.
    const NO_HANDLER: &str = "no exception handlers on this system";

    pub(super) fn register(_base: usize) -> Outcome {
        Outcome::Skipped(NO_HANDLER)
    }
}

#[cfg(test)]
mod tests {
    use super::fault::*;
    use super::*;
    use crate::guard::exception::{ACCESS_VIOLATION, ILLEGAL_INSTRUCTION};

    const BASE: u64 = 0x1_4000_0000;
    const BUFFER: u64 = 0x2_5F0B_1F70;
    const LIST_AT: u64 = 0x2_D09C_0000;
    /// The `ExceptionInformation[0]` of a write.
    const WRITE: usize = 1;

    /// The buffer's list as the crash had it, or another.
    fn memory(list: u64) -> impl Fn(u64) -> Option<u64> {
        move |at| (at == BUFFER + LIST).then_some(list)
    }

    fn fault(params: &[usize], rip: u64) -> Fault<'_> {
        Fault {
            code: ACCESS_VIOLATION,
            params,
            rip,
            rcx: LIST_AT,
            rsi: BUFFER,
        }
    }

    const AT: u64 = BASE + FAULT_AT as u64;

    #[test]
    fn the_exact_crash_is_matched() {
        let read = [READ, LIST_AT as usize];
        assert_eq!(
            buffer(BASE, &fault(&read, AT), memory(LIST_AT)),
            Some(BUFFER)
        );
    }

    #[test]
    fn another_place_a_write_or_another_list_goes_on() {
        let read = [READ, LIST_AT as usize];
        let next_instruction = AT + 3;
        assert_eq!(
            buffer(BASE, &fault(&read, next_instruction), memory(LIST_AT)),
            None
        );
        let write = [WRITE, LIST_AT as usize];
        assert_eq!(buffer(BASE, &fault(&write, AT), memory(LIST_AT)), None);
        let elsewhere = [READ, (LIST_AT + 8) as usize];
        assert_eq!(buffer(BASE, &fault(&elsewhere, AT), memory(LIST_AT)), None);
        let other_list = LIST_AT + 0x1000;
        assert_eq!(buffer(BASE, &fault(&read, AT), memory(other_list)), None);
        assert_eq!(buffer(0, &fault(&read, AT), memory(LIST_AT)), None);
        assert_eq!(buffer(BASE, &fault(&[], AT), memory(LIST_AT)), None);
        let illegal = Fault {
            code: ILLEGAL_INSTRUCTION,
            ..fault(&read, AT)
        };
        assert_eq!(buffer(BASE, &illegal, memory(LIST_AT)), None);
    }

    /// A reader of a title whose code at the guard's places is `lead` and `tail`.
    fn title(lead: Vec<u8>, tail: Vec<u8>) -> impl Fn(usize, &mut [u8]) -> bool {
        move |at, out| {
            let bytes = match at - BASE as usize {
                LEAD_AT => &lead,
                RESUME_AT => &tail,
                _ => return false,
            };
            out.len() == bytes.len() && {
                out.copy_from_slice(bytes);
                true
            }
        }
    }

    #[test]
    fn another_build_or_unreadable_code_gets_no_guard() {
        let mut other = LEAD_BYTES.to_vec();
        other[LEAD_BYTES.len() - 1] = 0x28;
        let read = title(other, RESUME_BYTES.to_vec());
        assert_eq!(
            install(BASE as usize, &read),
            Outcome::Skipped(NOT_EXPECTED)
        );
        let read = title(LEAD_BYTES.to_vec(), Vec::new());
        assert_eq!(
            install(BASE as usize, &read),
            Outcome::Skipped(NOT_READABLE)
        );
    }

    #[test]
    fn the_fault_is_the_leads_fourth_instruction() {
        assert_eq!(FAULT_AT - LEAD_AT, 9);
        assert_eq!(&LEAD_BYTES[9..12], &[0x48, 0x8B, 0x01]);
        let jz_after = LEAD_AT + 9;
        assert_eq!(jz_after + usize::from(LEAD_BYTES[8]), RESUME_AT);
    }
}
