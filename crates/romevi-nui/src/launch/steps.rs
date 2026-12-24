// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How long the steps of a host's start took, from its starting process to its first picture: said once
//! in the log, since each PC spends the time elsewhere.

use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

/// The host's argument that says when its starting process was made and when it got to work.
pub const ARGUMENT: &str = "--begun";
/// Between Windows' first moment (1601) and the one here (1970), in milliseconds.
const EPOCHS_APART: u64 = 11_644_473_600_000;
/// Windows counts time in 100-nanosecond units.
const UNITS_PER_MILLISECOND: u64 = 10_000;

/// Now, in milliseconds since 1970: the same for both processes.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |time| {
        u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
    })
}

/// When this process was made, as [`now`] counts; now when Windows does not say.
fn made() -> u64 {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: this process's own pseudo-handle; the four times are ours.
    if unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }.is_err() {
        return now();
    }
    let units = (u64::from(created.dwHighDateTime) << u32::BITS) | u64::from(created.dwLowDateTime);
    (units / UNITS_PER_MILLISECOND).saturating_sub(EPOCHS_APART)
}

/// The starting process's part, for the host's command line.
pub fn begun() -> String {
    format!("{ARGUMENT} {},{}", made(), now())
}

/// The steps so far, each with the moment it was over.
pub struct Steps {
    first: u64,
    done: Vec<(&'static str, u64)>,
}

impl Steps {
    /// The host's, whose `main` began when it `runs`; `begun` as its starting process said it.
    pub fn new(begun: Option<&str>, runs: u64) -> Self {
        let said = begun
            .and_then(|begun| begun.split_once(','))
            .and_then(|(made, ran)| Some((made.parse().ok()?, ran.parse().ok()?)));
        Self::of(said, made(), runs)
    }

    fn of(starter: Option<(u64, u64)>, made: u64, runs: u64) -> Self {
        let mut done = Vec::new();
        if let Some((_, ran)) = starter {
            done.push(("its starter", ran));
            done.push(("the sandbox", made));
        }
        done.push(("its program", runs));
        Self {
            first: starter.map_or(made, |(first, _)| first),
            done,
        }
    }

    /// `step` is over.
    pub fn done(&mut self, step: &'static str) {
        self.done.push((step, now()));
    }
}

impl std::fmt::Display for Steps {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let last = self.done.last().map_or(self.first, |(_, at)| *at);
        write!(to, "{} ms", last.saturating_sub(self.first))?;
        let mut before = self.first;
        for (index, (step, at)) in self.done.iter().enumerate() {
            let mark = if index == 0 { ":" } else { "," };
            write!(to, "{mark} {step} {} ms", at.saturating_sub(before))?;
            before = *at;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_is_said_with_its_own_time() {
        let mut steps = Steps::of(Some((1000, 1200)), 1900, 2000);
        steps.done.push(("the engine", 2300));
        assert_eq!(
            steps.to_string(),
            "1300 ms: its starter 200 ms, the sandbox 700 ms, its program 100 ms, the engine 300 ms"
        );
        assert_eq!(
            Steps::of(None, 1900, 2000).to_string(),
            "100 ms: its program 100 ms"
        );
    }

    #[test]
    fn this_process_was_made_before_now() {
        assert!(made() > 0 && made() <= now());
        assert!(Steps::new(Some("nonsense"), now()).done.len() == 1);
    }
}
