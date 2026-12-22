// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The process's memory in use, for the probe's report: the bytes the process holds of its own
//! (private), which a movie's player heap is part of. A leak shows as a count that keeps rising
//! while the probe makes and deletes movies.

/// The process's private bytes now, when Windows says.
pub(super) fn in_use() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    counters.cb = size;
    // SAFETY: the current process's pseudo handle; the counters are ours and their size is given.
    let read = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::from_mut(&mut counters).cast(),
            size,
        )
    };
    read.is_ok().then_some(counters.PrivateUsage as u64)
}
