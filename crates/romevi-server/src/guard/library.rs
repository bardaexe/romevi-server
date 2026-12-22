// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-server guard-host <library>`: this program as the process that runs the anti-cheat
//! library, which the server starts beside itself. It opens no socket and reads no setting: all
//! it knows comes over its standard input (`romevi_guard_api::host`).
use std::io;
use std::path::Path;

use romevi_guard_api::Library;
use romevi_guard_api::library::{Functions, names};

/// Runs the library at `path` for the server that started this process, until that is gone.
pub fn run(path: &Path) -> io::Result<()> {
    romevi_guard_api::host::serve(
        |config| load(path, config),
        io::stdin(),
        io::stdout().lock(),
    )
}

/// The library at `path`, started with `config`. It stays loaded until the process ends.
fn load(path: &Path, config: &[u8]) -> Result<Library, String> {
    let shown = path.file_name().unwrap_or_default().to_string_lossy();
    // SAFETY: loading runs the file's own start code. It is the file beside the server, put
    // there by whoever installed it, as this program was.
    let library = unsafe { libloading::Library::new(path) }
        .map_err(|error| format!("{shown} could not be loaded: {error}"))?;
    // Never unloaded: the functions below must stay callable.
    let library: &'static libloading::Library = Box::leak(Box::new(library));
    let missing = |error| format!("{shown} is not the anti-cheat: {error}");
    // SAFETY: the names are those of `Functions`' fields, whose types a library that has them
    // gives them; the library checks its version before anything else is called.
    let functions = unsafe {
        Functions {
            version: *library.get(names::VERSION.as_bytes()).map_err(missing)?,
            init: *library.get(names::INIT.as_bytes()).map_err(missing)?,
            feed: *library.get(names::FEED.as_bytes()).map_err(missing)?,
            poll: *library.get(names::POLL.as_bytes()).map_err(missing)?,
            shutdown: *library.get(names::SHUTDOWN.as_bytes()).map_err(missing)?,
        }
    };
    // SAFETY: the functions are the library's own, loaded for good, and used only here.
    unsafe { Library::start(functions, config) }.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_and_one_that_is_no_library_are_said() {
        for path in ["nowhere/anti-cheat.dll", file!()] {
            let why = load(Path::new(path), &[]).err().unwrap();
            assert!(why.contains("could not be loaded"), "{why}");
        }
    }
}
