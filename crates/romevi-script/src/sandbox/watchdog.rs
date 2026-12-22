// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bound for the tests that run scripts' loops: one that no limit stops fails the run, with its
//! name, instead of holding it.
use std::{sync::mpsc, time::Duration};

/// How long a case may take: far more than any needs, so only one that never ends meets it.
const HANGS: Duration = Duration::from_secs(60);

/// Run `case`; when it has not ended after [`HANGS`], say its name and end the process.
pub(crate) fn bounded<T>(name: &str, case: impl FnOnce() -> T) -> T {
    let (ended, waits) = mpsc::channel::<()>();
    let hung = name.to_owned();
    let watchdog = std::thread::spawn(move || {
        if waits.recv_timeout(HANGS) == Err(mpsc::RecvTimeoutError::Timeout) {
            eprintln!("no limit stopped it: {hung}");
            std::process::abort();
        }
    });
    let result = case();
    drop(ended);
    watchdog.join().unwrap();
    result
}
