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
// up, as one that is just ending refuses while it still reports itself running.

//! Install title guards while peer threads are stopped. Never overwrite an instruction a
//! suspended thread is about to resume within.
//!
//! Every other thread of the process is opened, then stopped; each one's instruction pointer is
//! checked to be outside the bytes to write; the bytes there are read again and compared with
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

/// Writes `bytes` over the code at `at`, which must still be `expected`, while every other
/// thread is stopped and none of them is inside those bytes.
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
    // SAFETY: the caller's promise.
    unsafe { os::replace(at, expected, bytes, read) }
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
    use super::{Read, Refused, still_there};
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
                    // live peer) remain fatal.
                    // SAFETY: the last error of this thread.
                    if unsafe { GetLastError() } != ERROR_INVALID_PARAMETER {
                        // SAFETY: the snapshot opened above.
                        unsafe { CloseHandle(snapshot) };
                        return Err("peer thread could not be opened");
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

    /// Stops every peer, and checks none is inside `site`. No allocations or locks from here
    /// until every peer is resumed by `Threads`' drop.
    fn stop(threads: &mut Threads, site: std::ops::Range<usize>) -> Result<(), Refused> {
        for thread in &mut threads.0 {
            // SAFETY: a handle this opened with the right to stop it.
            if unsafe { SuspendThread(thread.handle) } == SUSPEND_FAILED {
                if exited(thread.handle) {
                    continue;
                }
                return Err("peer thread could not be stopped");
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
            let rip = &context.0[CONTEXT_RIP_AT..CONTEXT_RIP_AT + 8];
            let rip = u64::from_le_bytes(rip.try_into().expect("eight bytes")) as usize;
            if site.contains(&rip) {
                return Err("peer is inside the patch site; restart to retry");
            }
        }
        Ok(())
    }

    /// A stopped peer whose registers Windows does not give. One that is just ending is such: it
    /// still counts as running, runs no code of the process any more, and is gone a moment later.
    const CONTEXT_UNREAD: Refused = "peer context could not be read";
    /// How often the patch is tried while a peer is ending.
    const TRIES: u32 = 20;
    /// Between two tries, with every peer running.
    const TRY_AGAIN: std::time::Duration = std::time::Duration::from_millis(1);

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
        for _ in 1..TRIES {
            // SAFETY: the caller's contract; a try that says this has changed nothing.
            match unsafe { replace_once(at, expected, bytes, read) } {
                Err(CONTEXT_UNREAD) => std::thread::sleep(TRY_AGAIN),
                done => return done,
            }
        }
        // SAFETY: as above.
        unsafe { replace_once(at, expected, bytes, read) }
    }

    /// One try at [`replace`].
    ///
    /// # Safety
    /// As [`super::replace`].
    unsafe fn replace_once(
        at: *mut u8,
        expected: &[u8],
        bytes: &[u8],
        read: Read<'_>,
    ) -> Result<(), Refused> {
        let mut threads = peers()?;
        stop(&mut threads, at as usize..at as usize + bytes.len())?;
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
    fn a_thread_counts_as_ended_only_once_it_has_ended() {
        use std::os::windows::io::AsRawHandle;
        /// Waits for the peer to end before the test gives up: enough for a loaded machine.
        const TRIES: usize = 200;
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
