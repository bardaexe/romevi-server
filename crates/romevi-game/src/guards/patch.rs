// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/code_patch.rs`. Changed by the ROME VI contributors, 2026: the code is read
// with the reader the caller gives (the game image's guarded read in the game), the
// Windows functions are declared here rather than taken from a crate, and one patch is written
// at a time (`PATCHING`). Commit f88ea510 (its pull request 1742) taken in 2026: a thread that
// refuses to be stopped or read is given up to `ENDING_WAIT_MS` to end before the patch is given
// up, as one that is just ending refuses while it still reports itself running. Changed for a join
// from single player: a thread that is inside a call the replaced bytes make, and would come back into
// them, counts as inside them; a patch refused because of such a thread is tried again.

//! Install title guards while peer threads are stopped. Never overwrite an instruction a
//! suspended thread is about to resume within.
//!
//! Every other thread of the process is opened, then stopped; each one's instruction pointer is
//! checked to be outside the bytes to write, and where those bytes hold a call, each one's stack is
//! looked through for the way back into them; the bytes there are read again and compared with
//! what was expected; only then is the jump written, and every thread is let go. All allocation
//! happens before the threads are stopped: a stopped thread may hold the heap's lock.

use std::sync::{Mutex, PoisonError};

/// Why a patch was not written, in words for the log.
pub type Refused = &'static str;

/// Reads `out.len()` bytes at an address into `out`; false when any of them cannot be read. It
/// runs while every other thread is stopped, so it must not allocate or take a lock.
pub type Read<'a> = &'a dyn Fn(usize, &mut [u8]) -> bool;

/// Held for the whole of one patch: two threads patching at once would each stop the other, and
/// none would be left to let them go. Taken before any thread is stopped and let go after all of
/// them run again, so a stopped thread waits for it at most and never holds it. It guards no
/// data, so a patch that panicked leaves nothing broken behind it and its poison is ignored.
/// It covers one loaded copy of the framework: a second copy in the same game has a lock of its
/// own, and the two could still stop each other.
static PATCHING: Mutex<()> = Mutex::new(());

/// The size of the buffer the code is read back into, piece by piece: a buffer of its own, as
/// nothing may allocate while the other threads are stopped.
const READ_BACK: usize = 64;

/// Why a patch is not written now, though it may be a moment later: a thread is there, or one is just
/// ending (Windows does not open it, stop it or give its registers; it still counts as running, runs no
/// code of the process any more, and is gone a moment later). Nothing has been changed then.
const NOT_OPENED: Refused = "peer thread could not be opened";
const NOT_STOPPED: Refused = "peer thread could not be stopped";
const CONTEXT_UNREAD: Refused = "peer context could not be read";
const INSIDE: Refused = "peer is inside the patch site";
const COMES_BACK: Refused = "peer is on its way back into the patch site";
/// The reasons that may be gone a moment later.
const FOR_NOW: [Refused; 5] = [NOT_OPENED, NOT_STOPPED, CONTEXT_UNREAD, INSIDE, COMES_BACK];
/// How often a patch is tried while a thread is in the way or ending, and the time between two tries.
const TRIES: usize = 50;
const TRY_AGAIN: std::time::Duration = std::time::Duration::from_millis(1);

/// `call rel32`: its opcode and its length.
const NEAR_CALL: u8 = 0xE8;
const NEAR_CALL_LEN: usize = 5;

/// Where a thread could come back into the middle of `code`, which is at `at`: after each near call
/// that ends before `code` does. A byte that only looks like a call gives an address nothing comes back
/// to, which does no harm. No place the framework patches holds another kind of call (read with a
/// disassembler).
fn ways_back(at: usize, code: &[u8]) -> Vec<usize> {
    (0..code.len().saturating_sub(NEAR_CALL_LEN))
        .filter(|&index| code[index] == NEAR_CALL)
        .map(|index| at + index + NEAR_CALL_LEN)
        .collect()
}

/// Writes `bytes` over the code at `at`, which must still be `expected`, while every other
/// thread is stopped and none of them is inside those bytes. With a thread in the way it is tried again.
///
/// # Safety
/// `at..at + bytes.len()` is mapped code whose first `expected.len()` bytes were checked by the
/// caller, and writing `bytes` there leaves code every thread may run.
pub unsafe fn replace(
    at: *mut u8,
    expected: &[u8],
    bytes: &[u8],
    read: Read<'_>,
) -> Result<(), Refused> {
    let _one_at_a_time = PATCHING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut result = Err(INSIDE);
    for _ in 0..TRIES {
        // SAFETY: the caller's promise.
        result = unsafe { os::replace(at, expected, bytes, read) };
        if !matches!(result, Err(why) if FOR_NOW.contains(&why)) {
            break;
        }
        std::thread::sleep(TRY_AGAIN);
    }
    result
}

/// Compares the code at `at` with `expected`, read again piece by piece into a buffer of its
/// own: the image may have gone since the caller looked.
fn still_there(at: usize, expected: &[u8], read: Read<'_>) -> Result<(), Refused> {
    let mut there = [0; READ_BACK];
    for (index, part) in expected.chunks(READ_BACK).enumerate() {
        let there = &mut there[..part.len()];
        if !read(at + index * READ_BACK, there) {
            return Err("code can't be read any more");
        }
        if there != part {
            return Err("code changed during installation");
        }
    }
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use super::{
        COMES_BACK, CONTEXT_UNREAD, INSIDE, NOT_OPENED, NOT_STOPPED, Read, Refused, still_there,
        ways_back,
    };
    use std::ffi::c_void;

    type Handle = *mut c_void;

    const INVALID_HANDLE: Handle = -1isize as Handle;
    const SNAPSHOT_THREADS: u32 = 0x4;
    const THREAD_GET_CONTEXT: u32 = 0x0008;
    const THREAD_SUSPEND_RESUME: u32 = 0x0002;
    /// The right to wait for a thread to end.
    const THREAD_SYNCHRONIZE: u32 = 0x0010_0000;
    /// What `OpenThread` fails with for a thread that exited after the snapshot.
    const ERROR_INVALID_PARAMETER: u32 = 87;
    /// What `WaitForSingleObject` gives when the thread has ended.
    const WAIT_OBJECT_0: u32 = 0;
    /// How long a thread that refuses to be stopped or read is given to end, in milliseconds.
    /// One that is just ending refuses already and still reports itself running, and is over
    /// well under a millisecond later; one still running after this keeps the patch out.
    const ENDING_WAIT_MS: u32 = 50;
    /// What `SuspendThread` gives when it fails.
    const SUSPEND_FAILED: u32 = u32::MAX;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;
    /// `CONTEXT_AMD64 | CONTEXT_CONTROL`: the instruction pointer among a few others.
    const CONTEXT_CONTROL: u32 = 0x10_0001;
    /// The size of an x64 `CONTEXT`, where its `ContextFlags` are and where its `Rip` is.
    const CONTEXT_SIZE: usize = 0x4D0;
    const CONTEXT_FLAGS_AT: usize = 0x30;
    const CONTEXT_RIP_AT: usize = 0xF8;
    /// Where its `Rsp` is.
    const CONTEXT_RSP_AT: usize = 0x98;
    /// `MEM_COMMIT`, and the protection of a stack.
    const COMMITTED: u32 = 0x1000;
    const PAGE_READWRITE: u32 = 0x04;

    /// `THREADENTRY32`.
    #[repr(C)]
    struct ThreadEntry {
        size: u32,
        usage: u32,
        thread: u32,
        process: u32,
        base_priority: i32,
        delta_priority: i32,
        flags: u32,
    }

    // windows-sys represents CONTEXT with C alignment (8), whereas the Windows x64
    // GetThreadContext contract requires a 16-byte-aligned buffer. Rust's incidental stack
    // placement must not determine whether installation works.
    #[repr(C, align(16))]
    struct AlignedContext([u8; CONTEXT_SIZE]);

    impl AlignedContext {
        fn register(&self, at: usize) -> usize {
            u64::from_le_bytes(self.0[at..at + 8].try_into().expect("eight bytes")) as usize
        }
    }

    /// `MEMORY_BASIC_INFORMATION`.
    #[repr(C)]
    struct Region {
        base: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition: u16,
        size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    use crate::guards::kernel::{FlushInstructionCache, GetCurrentProcess, VirtualProtect};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> Handle;
        fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
        fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetLastError() -> u32;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn OpenThread(access: u32, inherit: i32, thread: u32) -> Handle;
        fn SuspendThread(thread: Handle) -> u32;
        fn ResumeThread(thread: Handle) -> u32;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn GetThreadContext(thread: Handle, context: *mut AlignedContext) -> i32;
        fn VirtualQuery(at: *const c_void, region: *mut Region, size: usize) -> usize;
    }

    struct Thread {
        handle: Handle,
        held: bool,
    }
    struct Threads(Vec<Thread>);
    impl Drop for Threads {
        fn drop(&mut self) {
            for thread in self.0.iter().rev() {
                // SAFETY: handles this opened, resumed if this stopped them.
                unsafe {
                    if thread.held {
                        ResumeThread(thread.handle);
                    }
                    CloseHandle(thread.handle);
                }
            }
        }
    }

    /// Whether a thread that could not be stopped or read has ended, or ends within
    /// [`ENDING_WAIT_MS`]. The kernel is ending such a thread, so it waits for no stopped peer;
    /// the wait neither allocates nor takes a lock.
    pub(super) fn exited(handle: Handle) -> bool {
        // SAFETY: a handle this opened with the right to wait for it.
        unsafe { WaitForSingleObject(handle, ENDING_WAIT_MS) == WAIT_OBJECT_0 }
    }

    /// Every other thread of this process, opened.
    fn peers() -> Result<Threads, Refused> {
        let mut threads = Threads(Vec::new());
        // SAFETY: a snapshot of the threads, closed below.
        let snapshot = unsafe { CreateToolhelp32Snapshot(SNAPSHOT_THREADS, 0) };
        if snapshot == INVALID_HANDLE {
            return Err("thread snapshot failed");
        }
        // SAFETY: an all-integer struct, zeroed; its size set as the call asks.
        let mut entry: ThreadEntry = unsafe { std::mem::zeroed() };
        entry.size = size_of::<ThreadEntry>() as u32;
        // SAFETY: the snapshot and an entry of ours.
        let mut more = unsafe { Thread32First(snapshot, &mut entry) };
        if more == 0 {
            // SAFETY: the snapshot opened above.
            unsafe { CloseHandle(snapshot) };
            return Err("thread enumeration failed");
        }
        // SAFETY: plain queries of this process and thread.
        let (process, current) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
        while more != 0 {
            if entry.process == process && entry.thread != current {
                let access = THREAD_GET_CONTEXT | THREAD_SUSPEND_RESUME | THREAD_SYNCHRONIZE;
                // SAFETY: opens a thread by id; checked below.
                let handle = unsafe { OpenThread(access, 0, entry.thread) };
                if handle.is_null() {
                    // Snapshot entries can exit before OpenThread. An absent thread cannot
                    // execute the patched bytes; other failures (including denied access to a
                    // live peer) refuse this try.
                    // SAFETY: the last error of this thread.
                    if unsafe { GetLastError() } != ERROR_INVALID_PARAMETER {
                        // SAFETY: the snapshot opened above.
                        unsafe { CloseHandle(snapshot) };
                        return Err(NOT_OPENED);
                    }
                } else {
                    threads.0.push(Thread {
                        handle,
                        held: false,
                    });
                }
            }
            // SAFETY: as above.
            more = unsafe { Thread32Next(snapshot, &mut entry) };
        }
        // SAFETY: the snapshot opened above.
        unsafe { CloseHandle(snapshot) };
        Ok(threads)
    }

    /// Whether the stack a stopped thread is on, from `stack_pointer` to its end, holds one of `ways_back`.
    /// Neither allocates nor takes a lock.
    pub(super) fn comes_back(stack_pointer: usize, ways_back: &[usize]) -> bool {
        // SAFETY: an all-integer struct, zeroed.
        let mut region: Region = unsafe { std::mem::zeroed() };
        // SAFETY: a query; the region is ours and as large as said.
        let got = unsafe {
            VirtualQuery(
                stack_pointer as *const c_void,
                &mut region,
                size_of::<Region>(),
            )
        };
        if got == 0 || region.state != COMMITTED || region.protect != PAGE_READWRITE {
            return false;
        }
        let end = region.base + region.size;
        (stack_pointer.next_multiple_of(size_of::<usize>())..end)
            .step_by(size_of::<usize>())
            // SAFETY: aligned words of a committed, readable stack whose thread is stopped.
            .any(|at| ways_back.contains(&unsafe { std::ptr::read_volatile(at as *const usize) }))
    }

    /// Stops every peer, and checks none is inside `site` or comes back into it by one of `ways_back`. No
    /// allocations or locks from here until every peer is resumed by `Threads`' drop.
    fn stop(
        threads: &mut Threads,
        site: std::ops::Range<usize>,
        ways_back: &[usize],
    ) -> Result<(), Refused> {
        for thread in &mut threads.0 {
            // SAFETY: a handle this opened with the right to stop it.
            if unsafe { SuspendThread(thread.handle) } == SUSPEND_FAILED {
                if exited(thread.handle) {
                    continue;
                }
                return Err(NOT_STOPPED);
            }
            thread.held = true;
        }
        let mut context = AlignedContext([0; CONTEXT_SIZE]);
        context.0[CONTEXT_FLAGS_AT..CONTEXT_FLAGS_AT + 4]
            .copy_from_slice(&CONTEXT_CONTROL.to_le_bytes());
        for thread in threads.0.iter().filter(|thread| thread.held) {
            // SAFETY: a stopped thread this opened, and a 16-byte aligned context of ours.
            if unsafe { GetThreadContext(thread.handle, &mut context) } == 0 {
                if exited(thread.handle) {
                    continue;
                }
                return Err(CONTEXT_UNREAD);
            }
            if site.contains(&context.register(CONTEXT_RIP_AT)) {
                return Err(INSIDE);
            }
            if !ways_back.is_empty() && comes_back(context.register(CONTEXT_RSP_AT), ways_back) {
                return Err(COMES_BACK);
            }
        }
        Ok(())
    }

    /// See [`super::replace`].
    ///
    /// # Safety
    /// As [`super::replace`].
    pub(super) unsafe fn replace(
        at: *mut u8,
        expected: &[u8],
        bytes: &[u8],
        read: Read<'_>,
    ) -> Result<(), Refused> {
        // Only code that changes can be come back into wrongly.
        let ways_back = ways_back(at as usize, &expected[..expected.len().min(bytes.len())]);
        let mut threads = peers()?;
        stop(
            &mut threads,
            at as usize..at as usize + bytes.len(),
            &ways_back,
        )?;
        still_there(at as usize, expected, read)?;
        let mut old = 0;
        // SAFETY: the caller's mapped code, made writable for the copy, then put back.
        unsafe {
            if VirtualProtect(at.cast(), bytes.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err("code protection could not be changed");
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            let mut unused = 0;
            let protected = VirtualProtect(at.cast(), bytes.len(), old, &mut unused);
            let flushed = FlushInstructionCache(GetCurrentProcess(), at.cast(), bytes.len());
            if protected == 0 || flushed == 0 {
                return Err("guard installed but code protection/cache restoration failed");
            }
        }
        drop(threads);
        Ok(())
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    use super::{Read, Refused};

    pub(super) unsafe fn replace(
        _at: *mut u8,
        _expected: &[u8],
        _bytes: &[u8],
        _read: Read<'_>,
    ) -> Result<(), Refused> {
        Err("guards need Windows on x86-64")
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
pub(crate) mod tests {
    use super::super::kernel::{self, EXECUTE_READWRITE};
    use super::*;

    const NO_ACCESS: u32 = 0x01;
    const PAGE: usize = 4096;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReadProcessMemory(
            process: isize,
            at: *const u8,
            to: *mut u8,
            len: usize,
            read: *mut usize,
        ) -> i32;
    }

    /// The pseudo-handle of this process.
    const THIS_PROCESS: isize = -1;

    /// A read that fails instead of faulting, as the game image's read does: the tests' reader.
    pub(crate) fn read_own(at: usize, to: &mut [u8]) -> bool {
        let mut got = 0;
        // SAFETY: into our own buffer; from ourselves, where a bad address fails the call.
        at as u64 >= crate::image::LOWEST_ADDRESS
            && unsafe {
                ReadProcessMemory(
                    THIS_PROCESS,
                    at as *const u8,
                    to.as_mut_ptr(),
                    to.len(),
                    &mut got,
                )
            } != 0
            && got == to.len()
    }

    #[test]
    fn executable_patch_rechecks_bytes_and_resumes_peers() {
        // A thread that runs on meanwhile: it must be stopped and let go again.
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let peer = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            })
        };
        // SAFETY: memory of our own, executable, run only as the code written into it.
        unsafe {
            let p = kernel::allocate(PAGE, EXECUTE_READWRITE);
            assert!(!p.is_null());
            let first = [0xB8, 1, 0, 0, 0, 0xC3];
            let second = [0xB8, 2, 0, 0, 0, 0xC3];
            std::ptr::copy_nonoverlapping(first.as_ptr(), p, first.len());
            kernel::flush(p, first.len());
            let f: extern "system" fn() -> u32 = std::mem::transmute(p);
            assert_eq!(f(), 1);
            replace(p, &first, &second, &read_own).unwrap();
            assert_eq!(f(), 2);
            assert_eq!(
                replace(p, &first, &second, &read_own),
                Err("code changed during installation")
            );
            assert_eq!(f(), 2);
            // Longer than the buffer it is read into, and wrong at the end only.
            let long = std::slice::from_raw_parts(p, 100).to_vec();
            let mut wrong = long.clone();
            wrong[99] ^= 1;
            assert_eq!(
                replace(p, &wrong, &first, &read_own),
                Err("code changed during installation")
            );
            replace(p, &long, &first, &read_own).unwrap();
            assert_eq!(f(), 1);
            // The image went between the caller's look and the patch.
            assert!(kernel::protect(p, PAGE, NO_ACCESS));
            assert_eq!(
                replace(p, &first, &second, &read_own),
                Err("code can't be read any more")
            );
            kernel::free(p);
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        peer.join().unwrap();
    }

    #[test]
    fn a_way_back_is_after_each_call_that_ends_inside_the_bytes() {
        const AT: usize = 0x1000;
        // `call; nop; call`: only the first ends before the bytes do.
        let code = [0xE8, 1, 0, 0, 0, 0x90, 0xE8, 2, 0, 0, 0];
        assert_eq!(ways_back(AT, &code), [AT + 5]);
        assert_eq!(ways_back(AT, &code[..5]), [0usize; 0]);
        assert_eq!(ways_back(AT, &[0x90; 4]), [0usize; 0]);
    }

    #[test]
    fn a_way_back_on_a_stack_is_found_and_none_where_there_is_no_stack() {
        const THERE: usize = 0x7A3B_5C1D_0F2E_4968;
        let words = std::hint::black_box([0usize, THERE, 0]);
        let from = words.as_ptr() as usize;
        assert!(os::comes_back(from, &[THERE]));
        assert!(!os::comes_back(0, &[THERE]), "no stack there");
    }

    #[test]
    fn a_thread_inside_a_call_of_the_bytes_keeps_the_patch_out_until_it_is_back() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static ENTERED: AtomicBool = AtomicBool::new(false);
        static GO_ON: AtomicBool = AtomicBool::new(false);
        extern "system" fn waits() {
            ENTERED.store(true, Ordering::Release);
            while !GO_ON.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
        }
        /// Where the function the code calls is on the page, and the lengths of the parts.
        const CALLEE: usize = 0x40;
        // SAFETY: memory of our own, executable, run only as the code written into it.
        unsafe {
            let page = kernel::allocate(PAGE, EXECUTE_READWRITE);
            assert!(!page.is_null());
            // `sub rsp,28h; call CALLEE; mov eax,1; add rsp,28h; ret`.
            let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0xE8];
            code.extend(((CALLEE - 9) as i32).to_le_bytes());
            code.extend([0xB8, 1, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
            std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
            // `jmp [rip]; waits`.
            let mut callee = vec![0xFF, 0x25, 0, 0, 0, 0];
            callee.extend((waits as *const () as u64).to_le_bytes());
            std::ptr::copy_nonoverlapping(callee.as_ptr(), page.add(CALLEE), callee.len());
            kernel::flush(page, PAGE);
            let run: extern "system" fn() -> u32 = std::mem::transmute(page);
            let peer = std::thread::spawn(move || run());
            while !ENTERED.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            // The same function giving 2: its call and what follows it change.
            let mut changed = code.clone();
            changed[10] = 2;
            // One try alone, so past `replace`, which tries again; the lock it takes is needed all the
            // same: without it this and another test's patch stop each other.
            let tried = {
                let _one_at_a_time = PATCHING.lock().unwrap_or_else(PoisonError::into_inner);
                os::replace(page, &code, &changed, &read_own)
            };
            assert_eq!(tried, Err(COMES_BACK));
            GO_ON.store(true, Ordering::Release);
            assert_eq!(peer.join().unwrap(), 1, "it came back into the old code");
            replace(page, &code, &changed, &read_own).unwrap();
            assert_eq!(run(), 2);
            kernel::free(page);
        }
    }

    #[test]
    fn a_thread_counts_as_ended_only_once_it_has_ended() {
        use std::os::windows::io::AsRawHandle;
        /// Waits for the peer to end before the test gives up: enough for a loaded machine.
        const TRIES: usize = 50;
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let peer = std::thread::spawn(move || {
            let _ = wait.recv();
        });
        let handle = peer.as_raw_handle();
        assert!(!os::exited(handle), "a thread still running has not ended");
        go.send(()).unwrap();
        assert!(
            (0..TRIES).any(|_| os::exited(handle)),
            "a thread that returned has ended"
        );
        peer.join().unwrap();
    }

    #[test]
    fn threads_that_end_meanwhile_do_not_refuse_a_patch() {
        const ROUNDS: usize = 50;
        const FIRST: [u8; 6] = [0xB8, 1, 0, 0, 0, 0xC3];
        const SECOND: [u8; 6] = [0xB8, 2, 0, 0, 0, 0xC3];
        let patched = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !patched.load(std::sync::atomic::Ordering::Acquire) {
                    let _ = std::thread::spawn(|| {}).join();
                }
            });
            // SAFETY: memory of the test's own, executable, that nothing runs.
            let results: Vec<_> = unsafe {
                let page = kernel::allocate(PAGE, EXECUTE_READWRITE);
                assert!(!page.is_null());
                std::ptr::copy_nonoverlapping(FIRST.as_ptr(), page, FIRST.len());
                let results = (0..ROUNDS)
                    .flat_map(|_| {
                        [
                            replace(page, &FIRST, &SECOND, &read_own),
                            replace(page, &SECOND, &FIRST, &read_own),
                        ]
                    })
                    .collect();
                kernel::free(page);
                results
            };
            patched.store(true, std::sync::atomic::Ordering::Release);
            assert!(results.iter().all(Result::is_ok), "{results:?}");
        });
    }

    #[test]
    fn two_threads_that_patch_at_once_both_end() {
        /// Patches each thread writes: enough for them to meet many times.
        const ROUNDS: usize = 50;
        const FIRST: [u8; 6] = [0xB8, 1, 0, 0, 0, 0xC3];
        const SECOND: [u8; 6] = [0xB8, 2, 0, 0, 0, 0xC3];
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    // SAFETY: memory of this thread's own, executable, that nothing runs.
                    unsafe {
                        let page = kernel::allocate(PAGE, EXECUTE_READWRITE);
                        assert!(!page.is_null());
                        std::ptr::copy_nonoverlapping(FIRST.as_ptr(), page, FIRST.len());
                        start.wait();
                        for _ in 0..ROUNDS {
                            replace(page, &FIRST, &SECOND, &read_own).unwrap();
                            replace(page, &SECOND, &FIRST, &read_own).unwrap();
                        }
                        kernel::free(page);
                    }
                });
            }
        });
    }
}
