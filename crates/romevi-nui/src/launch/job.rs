// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The job the host runs in: one process, memory and processor capped.

use std::{ffi::c_void, os::windows::io::OwnedHandle};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE, JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
    JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicUIRestrictions,
    JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::core::PCWSTR;

use super::*;

/// The processors assumed when the PC does not say how many it has.
const ASSUMED_PROCESSORS: usize = 4;
/// The memory the host may commit by default: 2 GiB.
const DEFAULT_MEMORY: usize = 2 << 30;
/// The host may use half of the PC's processors by default (the PC's count divided by this) ...
///
/// A quarter was too little: beside a game that keeps every core busy, a page whose script
/// works 50 ms in a row (a menu that opens or re-renders) froze for 100 to 270 ms about once a
/// second, although the host used under one processor of its two; with three eighths or more
/// the freezes were gone (`drive --load 8`, 8 threads).
const SHARE_OF_THE_PC: f32 = 2.0;
/// ... and at least two processors' worth.
const MIN_PROCESSORS: f32 = 2.0;
/// A job's processor rate for all of the PC: the rate counts hundredths of a percent.
const FULL_RATE: u32 = 10_000;
/// The lowest processor rate given: 1% of the PC.
const MIN_RATE: f32 = 100.0;

/// What the host may use.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most memory it may commit, in bytes.
    pub memory: usize,
    /// The share of the processors it may use: 1.0 is one processor's worth.
    pub processors: f32,
}

impl Limits {
    /// The limits on a PC of `count` processors: 2 GiB, and two processors' worth, or half of
    /// the PC if that is more.
    pub fn for_processors(count: usize) -> Self {
        Self {
            memory: DEFAULT_MEMORY,
            processors: (count as f32 / SHARE_OF_THE_PC).max(MIN_PROCESSORS),
        }
    }
}

impl Default for Limits {
    /// 2 GiB, and two processors' worth, or half of the PC if that is more
    /// ([`Limits::for_processors`] with this PC's count).
    ///
    /// The processor cap stays with the host's raised [`Priority`]: the priority decides who
    /// runs first when both want a processor, the cap how much the host may take in all, so a
    /// page that spins its script still cannot take more than its share from the game.
    fn default() -> Self {
        Self::for_processors(processor_count())
    }
}

/// The PC's processors, or [`ASSUMED_PROCESSORS`] when it does not say.
fn processor_count() -> usize {
    std::thread::available_parallelism().map_or(ASSUMED_PROCESSORS, |count| count.get())
}

/// The job's processor rate (hundredths of a percent of the PC) for a share of `processors`
/// on a PC of `count`: never more than all of it, never under [`MIN_RATE`].
fn rate(processors: f32, count: usize) -> u32 {
    ((processors / count as f32).min(1.0) * FULL_RATE as f32).max(MIN_RATE) as u32
}

/// The job the host runs in. Under Wine what it cannot hold is left out.
pub(super) fn job(limits: &Limits, wine: bool) -> Result<OwnedHandle, String> {
    // SAFETY: an anonymous job, owned below.
    let job =
        owned(unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|e| error("a job", e))?);
    let mut extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    extended.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    extended.BasicLimitInformation.ActiveProcessLimit = 1;
    extended.ProcessMemoryLimit = limits.memory;
    let set = |class, value: *const c_void, size: usize| {
        // SAFETY: `value` points to a structure of `size` bytes of the class.
        unsafe { SetInformationJobObject(handle(&job), class, value, size as u32) }
    };
    let held = set(
        JobObjectExtendedLimitInformation,
        (&raw const extended).cast(),
        std::mem::size_of_val(&extended),
    );
    if let Err(e) = held
        && !wine
    {
        return Err(error("the job's limits", e));
    }
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    };
    let held = set(
        JobObjectBasicUIRestrictions,
        (&raw const ui).cast(),
        std::mem::size_of_val(&ui),
    );
    if let Err(e) = held
        && !wine
    {
        return Err(error("the job's window limits", e));
    }
    let rate = rate(limits.processors, processor_count());
    let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
        ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
        ..Default::default()
    };
    cpu.Anonymous.CpuRate = rate;
    let held = set(
        JobObjectCpuRateControlInformation,
        (&raw const cpu).cast(),
        std::mem::size_of_val(&cpu),
    );
    if let Err(e) = held
        && !wine
        && rate < FULL_RATE
    {
        return Err(error("the job's processor limit", e));
    }
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cap_is_half_the_pc_and_at_least_two_processors() {
        for (count, processors, expected_rate) in [
            (8, 4.0, 5000),
            (16, 8.0, 5000),
            (4, 2.0, 5000),
            (2, 2.0, FULL_RATE),
        ] {
            let limits = Limits::for_processors(count);
            assert_eq!(limits.processors, processors, "{count} processors");
            assert_eq!(
                rate(limits.processors, count),
                expected_rate,
                "{count} processors"
            );
        }
    }

    #[test]
    fn the_rate_stays_within_all_of_the_pc_and_the_lowest_rate() {
        assert_eq!(rate(Limits::for_processors(1).processors, 1), FULL_RATE);
        assert_eq!(rate(0.001, 8), MIN_RATE as u32);
    }
}
