// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One time for the host and the game, by which a picture's age is known.

unsafe extern "system" {
    fn QueryPerformanceCounter(count: *mut i64) -> i32;
    fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
}

/// The time in microseconds, the same in every program of the PC; never 0.
pub fn clock() -> u64 {
    let (mut count, mut frequency) = (0i64, 1i64);
    // SAFETY: Windows writes one number into each of ours; neither can fail on a Windows of today.
    unsafe {
        QueryPerformanceCounter(&mut count);
        QueryPerformanceFrequency(&mut frequency);
    }
    let microseconds = i128::from(count) * 1_000_000 / i128::from(frequency.max(1));
    (microseconds as u64).max(1)
}
