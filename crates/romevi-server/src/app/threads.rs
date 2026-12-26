// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `server.threads` (`sv_threads` on the console): how many threads (lanes) answer the players
//! at most. Not set, it is one less than the processors the machine lets this process use, so
//! nobody has to set it: a lane that nobody needs sleeps, and few players need one. It is for an
//! owner who keeps processors for something else on the same machine.

use std::thread::available_parallelism;

use crate::config::{Setting, Takes, Value, place};

/// The setting's name.
const NAME: &str = "sv_threads";
/// The processors left to everything else the server does: the resources' scripts, the socket,
/// the games' requests and the console.
const KEPT: usize = 1;
/// More lanes than this no number of players fills.
const MOST: usize = 64;

/// The setting of the lanes: read at start.
pub(crate) const SETTINGS: &[Setting] = &[Setting::start(
    NAME,
    place("server", "threads"),
    Takes::Whole(0, MOST as u64, ""),
    Value::Whole(0),
    module_path!(),
)];

/// The most lanes server.toml allows, if it sets them; none when it is automatic (0). The
/// reader has checked the value: one out of range counts as automatic.
pub(crate) fn read(variables: &[(String, String)]) -> Option<usize> {
    variables
        .iter()
        .rev()
        .find(|(key, _)| key == NAME)
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .filter(|threads| (1..=MOST).contains(threads))
}

/// How many lanes to start: what the owner `set`, or one for each of the `processors` but those
/// [`KEPT`]; one at least.
pub(crate) fn lanes(set: Option<usize>, processors: usize) -> usize {
    set.unwrap_or(processors.saturating_sub(KEPT))
        .clamp(1, MOST)
}

/// The processors this process may use: those of the machine, less where it is held to fewer.
/// Linux counts what the process is pinned to and a container's processor limit; Windows does
/// not count a process's affinity, so it is asked for that apart.
pub(crate) fn processors() -> usize {
    let machine = available_parallelism().map_or(1, usize::from);
    allowed().map_or(machine, |allowed| allowed.min(machine))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn allowed() -> Option<usize> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessAffinityMask(
            process: *mut c_void,
            allowed: *mut usize,
            machine: *mut usize,
        ) -> i32;
    }
    let (mut allowed, mut machine) = (0usize, 0usize);
    // SAFETY: the process's own pseudo handle is always valid and needs no closing, and both
    // pointers are to live locals of the width Windows writes (a DWORD_PTR each).
    let answered =
        unsafe { GetProcessAffinityMask(GetCurrentProcess(), &raw mut allowed, &raw mut machine) };
    // No processor at all is the answer for a process spread over groups of 64: not held.
    (answered != 0 && allowed != 0).then_some(allowed.count_ones() as usize)
}

#[cfg(not(windows))]
fn allowed() -> Option<usize> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(value: &str) -> Vec<(String, String)> {
        vec![(NAME.to_owned(), value.to_owned())]
    }

    #[test]
    fn a_small_machine_gets_one_lane_and_no_machine_more_than_a_server_fills() {
        for (processors, expected) in [(0, 1), (1, 1), (2, 1), (4, 3), (16, 15), (200, MOST)] {
            assert_eq!(lanes(None, processors), expected, "{processors}");
        }
    }

    #[test]
    fn what_the_owner_sets_counts_whatever_the_machine_has() {
        assert_eq!(lanes(Some(1), 32), 1);
        assert_eq!(lanes(Some(6), 4), 6);
        assert_eq!(read(&[]), None);
        assert_eq!(read(&set("0")), None);
        assert_eq!(read(&set(" 4 ")), Some(4));
        assert_eq!(read(&set("65")), None);
        assert!(SETTINGS[0].check("64").is_ok());
        assert!(SETTINGS[0].check("65").is_err());
    }

    #[test]
    fn this_process_has_a_processor() {
        let machine = available_parallelism().map_or(1, usize::from);
        assert!((1..=machine).contains(&processors()));
    }
}
