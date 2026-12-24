// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The program the launcher runs to start the overlay's host ([`super::social`]): it starts
//! `romevi-nui.exe` locked down, on its own standard input and output, and lives as long as that does.
//!
//! It is a small program of its own, `romevi-nui-start.exe`: the engine's takes seconds to load on a PC
//! whose processor is busy, and `romevi-nui.exe --social-start`, which does the same, loads it twice.

use std::{collections::BTreeMap, path::PathBuf};

use super::{Limits, Options, Priority, social, steps};
use crate::{ipc, social::ipc::Starting};

/// The host's program, beside the one that starts it.
const HOST: &str = "romevi-nui.exe";

/// The size the host starts at when the launcher names none; the game says its frame's.
const FIRST_SIZE: (u32, u32) = (1920, 1080);
/// The exit code when there was no host to start, or none to ask for its own.
const NO_HOST: u32 = 1;

/// The host's program in the folder of this one.
fn host_program() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map(|program| program.with_file_name(HOST))
        .map_err(|error| error.to_string())
}

fn options(values: &BTreeMap<String, String>) -> Options {
    let number = |name: &str| values.get(name)?.parse::<u32>().ok();
    Options {
        // The chat and the pictures; the engine holds it to them.
        network: true,
        width: number("--width").unwrap_or(FIRST_SIZE.0),
        height: number("--height").unwrap_or(FIRST_SIZE.1),
        limits: Limits::default(),
        strict_handles: number("--strict-handles") != Some(0),
        priority: Priority::AboveNormal,
    }
}

/// A command line's names and values.
pub fn values(mut args: impl Iterator<Item = String>) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    while let (Some(name), Some(value)) = (args.next(), args.next()) {
        values.insert(name, value);
    }
    values
}

/// Start the host as the command line's `values` say, tell its links on standard output, and wait
/// for its end.
pub fn start(values: &BTreeMap<String, String>) -> ! {
    let begun = steps::begun();
    social::raise_this_process();
    let started =
        host_program().and_then(|program| social::start(&program, &options(values), &begun));
    let (word, host) = match started {
        Ok(host) => (host.started(), Some(host)),
        Err(why) => (Starting::Failed { why }, None),
    };
    // The host's own words go to the same pipe: this line is written whole before it runs.
    let told = ipc::write(&mut std::io::stdout().lock(), &word).is_ok();
    let code = host
        .filter(|_| told)
        .and_then(|host| {
            host.resume();
            host.wait(None)
        })
        .unwrap_or(NO_HOST);
    std::process::exit(code as i32);
}
