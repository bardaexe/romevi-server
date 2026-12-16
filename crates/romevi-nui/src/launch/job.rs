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

/// What the host may use.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most memory it may commit, in bytes.
    pub memory: usize,
    /// The share of the processors it may use: 1.0 is one processor's worth.
    pub processors: f32,
}

impl Default for Limits {
    /// 2 GiB, and two processors' worth (or a quarter of the PC, if that is more).
    ///
    /// The processor cap stays with the host's raised [`Priority`]: the priority decides who
    /// runs first when both want a processor, the cap how much the host may take in all, so a
    /// page that spins its script still cannot take more than its share from the game.
    fn default() -> Self {
        let count = std::thread::available_parallelism().map_or(4, |count| count.get());
        Self {
            memory: 2 << 30,
            processors: (count as f32 / 4.0).max(2.0),
        }
    }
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
    let count = std::thread::available_parallelism().map_or(4, |count| count.get()) as f32;
    let rate = ((limits.processors / count).min(1.0) * 10_000.0).max(100.0) as u32;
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
        && rate < 10_000
    {
        return Err(error("the job's processor limit", e));
    }
    Ok(job)
}
