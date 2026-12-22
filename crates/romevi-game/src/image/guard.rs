// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A native that faults fails its call instead of ending the game.
//!
//! Servers are not trusted, and a native given a wrong argument can read or write where
//! there is nothing. [`call`] runs a handler with a marker on this thread; a vectored
//! exception handler, last in line so the runtime's own handlers (its memory watches) come
//! first, sees a hardware fault on a marked thread and resumes at the point the call was
//! made from, with the registers a function must preserve put back. The call then reports
//! the fault.
//!
//! What this cannot do: a native that loops forever, overflows the stack, or writes through
//! a pointer that happens to be valid (corrupting the game instead of faulting) is not
//! caught, and a native stopped half-way may leave a structure half written. Every native
//! holds the game's native lock while it runs: one stopped half-way never lets it go, and no
//! native could run again. So the callers end the game after any fault inside a native
//! (`crate::natives::fault_checked`), naming it, rather than let it freeze; what the lock reads
//! then (`crate::lock`) goes in the log. It turns the common crash (a null or wild pointer)
//! from a frozen or vanished game into a clear ending; it does not make a bad call safe.

/// The Windows exception codes (`NTSTATUS`, from `ntstatus.h`) this names or catches.
pub mod exception {
    pub const ACCESS_VIOLATION: u32 = 0xC000_0005;
    pub const IN_PAGE_ERROR: u32 = 0xC000_0006;
    pub const ILLEGAL_INSTRUCTION: u32 = 0xC000_001D;
    pub const PRIVILEGED_INSTRUCTION: u32 = 0xC000_0096;
    pub const INTEGER_DIVIDE_BY_ZERO: u32 = 0xC000_0094;
    pub const INTEGER_OVERFLOW: u32 = 0xC000_0095;
    pub const ARRAY_BOUNDS_EXCEEDED: u32 = 0xC000_008C;
    pub const DATATYPE_MISALIGNMENT: u32 = 0xC000_0002;
    pub const FLOAT_DIVIDE_BY_ZERO: u32 = 0xC000_008E;
    pub const FLOAT_INVALID_OPERATION: u32 = 0xC000_0090;
}

/// Why a guarded call did not finish: the exception's code and the address it happened at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Fault {
    pub code: u32,
    pub at: u64,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.code {
            exception::ACCESS_VIOLATION => "an access violation",
            exception::ILLEGAL_INSTRUCTION | exception::PRIVILEGED_INSTRUCTION => {
                "an illegal instruction"
            }
            exception::INTEGER_DIVIDE_BY_ZERO => "a division by zero",
            exception::IN_PAGE_ERROR => "a page that could not be read",
            _ => "a fault",
        };
        write!(f, "{what} at {:#x}", self.at)
    }
}

/// What a vectored exception handler is given and how it answers, for the other handlers of
/// this crate (the crash guards').
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) mod handler {
    pub(crate) use super::imp::{
        AddVectoredExceptionHandler, CONTINUE_EXECUTION, CONTINUE_SEARCH, ExceptionPointers,
        MOST_PARAMETERS, RCX, RIP, RSI,
    };
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod imp {
    use super::{Fault, exception};
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::sync::Once;

    /// What the landing code puts back, filled on the way in.
    #[repr(C, align(16))]
    struct Frame {
        /// rbx, rbp, rdi, rsi, r12, r13, r14, r15.
        registers: [u64; 8],
        stack: u64,
        landing: u64,
        /// xmm6 to xmm15.
        vectors: [[u8; 16]; 10],
        fault: Fault,
        previous: *mut Frame,
    }

    unsafe extern "C" {
        /// Save the frame, call `handler(argument)`, return 1; or, resumed at its landing
        /// by the exception handler with `rcx` the frame, restore and return 0.
        fn romevi_guarded_call(
            handler: unsafe extern "C" fn(*mut c_void),
            argument: *mut c_void,
            frame: *mut Frame,
        ) -> u32;
    }

    std::arch::global_asm!(
        ".globl romevi_guarded_call",
        "romevi_guarded_call:",
        "mov [r8 + 0x00], rbx",
        "mov [r8 + 0x08], rbp",
        "mov [r8 + 0x10], rdi",
        "mov [r8 + 0x18], rsi",
        "mov [r8 + 0x20], r12",
        "mov [r8 + 0x28], r13",
        "mov [r8 + 0x30], r14",
        "mov [r8 + 0x38], r15",
        "mov [r8 + 0x40], rsp",
        "lea rax, [rip + 2f]",
        "mov [r8 + 0x48], rax",
        "movdqu [r8 + 0x50], xmm6",
        "movdqu [r8 + 0x60], xmm7",
        "movdqu [r8 + 0x70], xmm8",
        "movdqu [r8 + 0x80], xmm9",
        "movdqu [r8 + 0x90], xmm10",
        "movdqu [r8 + 0xa0], xmm11",
        "movdqu [r8 + 0xb0], xmm12",
        "movdqu [r8 + 0xc0], xmm13",
        "movdqu [r8 + 0xd0], xmm14",
        "movdqu [r8 + 0xe0], xmm15",
        "sub rsp, 0x28",
        "mov rax, rcx",
        "mov rcx, rdx",
        "call rax",
        "add rsp, 0x28",
        "mov eax, 1",
        "ret",
        "2:",
        "mov rbx, [rcx + 0x00]",
        "mov rbp, [rcx + 0x08]",
        "mov rdi, [rcx + 0x10]",
        "mov rsi, [rcx + 0x18]",
        "mov r12, [rcx + 0x20]",
        "mov r13, [rcx + 0x28]",
        "mov r14, [rcx + 0x30]",
        "mov r15, [rcx + 0x38]",
        "movdqu xmm6, [rcx + 0x50]",
        "movdqu xmm7, [rcx + 0x60]",
        "movdqu xmm8, [rcx + 0x70]",
        "movdqu xmm9, [rcx + 0x80]",
        "movdqu xmm10, [rcx + 0x90]",
        "movdqu xmm11, [rcx + 0xa0]",
        "movdqu xmm12, [rcx + 0xb0]",
        "movdqu xmm13, [rcx + 0xc0]",
        "movdqu xmm14, [rcx + 0xd0]",
        "movdqu xmm15, [rcx + 0xe0]",
        "xor eax, eax",
        "ret",
    );

    thread_local! {
        /// The innermost guarded call on this thread.
        static ACTIVE: Cell<*mut Frame> = const { Cell::new(std::ptr::null_mut()) };
    }

    /// `EXCEPTION_MAXIMUM_PARAMETERS`.
    pub(crate) const MOST_PARAMETERS: usize = 15;

    /// `EXCEPTION_POINTERS`: what a vectored handler is given.
    #[repr(C)]
    pub(crate) struct ExceptionPointers {
        pub(crate) record: *const ExceptionRecord,
        pub(crate) context: *mut u8,
    }
    /// `EXCEPTION_RECORD`.
    #[repr(C)]
    pub(crate) struct ExceptionRecord {
        pub(crate) code: u32,
        pub(crate) flags: u32,
        pub(crate) chained: *const ExceptionRecord,
        pub(crate) address: *const c_void,
        pub(crate) parameters: u32,
        pub(crate) information: [usize; MOST_PARAMETERS],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(crate) fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*mut ExceptionPointers) -> i32,
        ) -> *mut c_void;
    }

    /// Offsets in the x64 `CONTEXT`.
    pub(crate) const RCX: usize = 0x80;
    const RSP: usize = 0x98;
    pub(crate) const RSI: usize = 0xA8;
    pub(crate) const RIP: usize = 0xF8;
    /// `EXCEPTION_CONTINUE_EXECUTION` and `EXCEPTION_CONTINUE_SEARCH`.
    pub(crate) const CONTINUE_EXECUTION: i32 = -1;
    pub(crate) const CONTINUE_SEARCH: i32 = 0;

    /// Hardware faults a wrong argument causes. Not debugger, C++ or guard-page exceptions,
    /// and not a stack overflow, which cannot be resumed from like this.
    fn caught(code: u32) -> bool {
        matches!(
            code,
            exception::ACCESS_VIOLATION
                | exception::IN_PAGE_ERROR
                | exception::ILLEGAL_INSTRUCTION
                | exception::PRIVILEGED_INSTRUCTION
                | exception::INTEGER_DIVIDE_BY_ZERO
                | exception::INTEGER_OVERFLOW
                | exception::ARRAY_BOUNDS_EXCEEDED
                | exception::DATATYPE_MISALIGNMENT
                | exception::FLOAT_DIVIDE_BY_ZERO
                | exception::FLOAT_INVALID_OPERATION
        )
    }

    unsafe extern "system" fn on_exception(pointers: *mut ExceptionPointers) -> i32 {
        let frame = ACTIVE.get();
        if frame.is_null() || pointers.is_null() {
            return CONTINUE_SEARCH;
        }
        // SAFETY: the system passes valid pointers for the length of this call; `frame` is
        // the live frame of the guarded call this thread is inside.
        unsafe {
            let (record, context) = ((*pointers).record, (*pointers).context);
            if record.is_null() || context.is_null() || !caught((*record).code) {
                return CONTINUE_SEARCH;
            }
            (*frame).fault = Fault {
                code: (*record).code,
                at: (*record).address as u64,
            };
            context.add(RCX).cast::<u64>().write_unaligned(frame as u64);
            context
                .add(RSP)
                .cast::<u64>()
                .write_unaligned((*frame).stack);
            context
                .add(RIP)
                .cast::<u64>()
                .write_unaligned((*frame).landing);
        }
        CONTINUE_EXECUTION
    }

    static INSTALL: Once = Once::new();

    pub unsafe fn call(
        handler: unsafe extern "C" fn(*mut c_void),
        argument: *mut c_void,
    ) -> Result<(), Fault> {
        // Last in line: the runtime's own handlers decide first what is theirs.
        // SAFETY: the handler is a static function that lives as long as the program.
        INSTALL.call_once(|| unsafe {
            AddVectoredExceptionHandler(0, on_exception);
        });
        let mut frame = Frame {
            registers: [0; 8],
            stack: 0,
            landing: 0,
            vectors: [[0; 16]; 10],
            fault: Fault { code: 0, at: 0 },
            previous: ACTIVE.get(),
        };
        ACTIVE.set(&mut frame);
        // SAFETY: the caller's promise for `handler` and `argument`; `frame` lives on this
        // stack frame for the whole call, and is unmarked before it goes.
        let finished = unsafe { romevi_guarded_call(handler, argument, &mut frame) };
        ACTIVE.set(frame.previous);
        if finished == 1 {
            Ok(())
        } else {
            Err(frame.fault)
        }
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod imp {
    use super::Fault;
    use std::ffi::c_void;

    pub unsafe fn call(
        handler: unsafe extern "C" fn(*mut c_void),
        argument: *mut c_void,
    ) -> Result<(), Fault> {
        // SAFETY: the caller's promise.
        unsafe { handler(argument) };
        Ok(())
    }
}

/// Call `handler(argument)`; a hardware fault inside it ends the call with the fault
/// instead of the program.
///
/// # Safety
/// `handler` must be callable with `argument` on this thread. After a fault, whatever the
/// handler was doing stays half done: no destructor of its frames runs.
pub unsafe fn call(
    handler: unsafe extern "C" fn(*mut std::ffi::c_void),
    argument: *mut std::ffi::c_void,
) -> Result<(), Fault> {
    // SAFETY: the caller's promise, passed on.
    unsafe { imp::call(handler, argument) }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::ffi::c_void;

    unsafe extern "C" fn writes(argument: *mut c_void) {
        // SAFETY: the test passes either a live u64 or an address nothing is mapped at.
        unsafe { argument.cast::<u64>().write_volatile(7) };
    }

    unsafe extern "C" fn divides(argument: *mut c_void) {
        // SAFETY: the test passes a live u32.
        let by = unsafe { argument.cast::<u32>().read_volatile() };
        let mut out = 0u32;
        // A division the compiler cannot check: the processor faults on zero.
        // SAFETY: plain arithmetic on registers.
        unsafe {
            std::arch::asm!("xor edx, edx", "div ecx", inout("eax") 10u32 => out, in("ecx") by, out("edx") _);
        }
        std::hint::black_box(out);
    }

    unsafe extern "C" fn nested(argument: *mut c_void) {
        // SAFETY: a guarded call inside a guarded call; the inner one faults.
        let inner = unsafe { call(writes, 0x10 as *mut c_void) };
        assert!(inner.is_err());
        // SAFETY: the test passes a live u64.
        unsafe { argument.cast::<u64>().write_volatile(9) };
    }

    #[test]
    fn a_fault_ends_the_call_and_nothing_else() {
        let mut value = 0u64;
        // SAFETY: `writes` gets a live u64.
        assert_eq!(unsafe { call(writes, (&raw mut value).cast()) }, Ok(()));
        assert_eq!(value, 7);
        // A null and a wild pointer, many times: the thread goes on each time.
        for address in [0usize, 0x10, 0xFFFF_8000_0000_0000] {
            for _ in 0..100 {
                // SAFETY: the fault is the point.
                let fault = unsafe { call(writes, address as *mut c_void) }.unwrap_err();
                assert_eq!(fault.code, 0xC000_0005);
                assert!(fault.to_string().starts_with("an access violation at 0x"));
            }
        }
        let mut zero = 0u32;
        // SAFETY: `divides` gets a live u32.
        let fault = unsafe { call(divides, (&raw mut zero).cast()) }.unwrap_err();
        assert_eq!(fault.code, 0xC000_0094);
        // Preserved registers came back: values kept across the faults are intact.
        let kept: Vec<u64> = (0..64).map(|n| n * 3).collect();
        // SAFETY: the fault is the point.
        assert!(unsafe { call(writes, std::ptr::null_mut()) }.is_err());
        assert_eq!(kept.iter().sum::<u64>(), 3 * 63 * 64 / 2);
        // An inner fault does not end the outer call.
        // SAFETY: `nested` gets a live u64.
        assert_eq!(unsafe { call(nested, (&raw mut value).cast()) }, Ok(()));
        assert_eq!(value, 9);
        // And calls still work.
        // SAFETY: `writes` gets a live u64.
        assert_eq!(unsafe { call(writes, (&raw mut value).cast()) }, Ok(()));
        assert_eq!(value, 7);
    }
}
