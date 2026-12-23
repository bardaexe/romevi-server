// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `framework.log` in the ROME VI home folder: what the framework did, for bug reports.

use std::path::Path;
use std::sync::Mutex;

pub const FILE: &str = "framework.log";

/// Start logging to `home/framework.log`, replacing the previous session's log. The folder is
/// made when it is not there yet (a new package has none). Logging is best effort: a folder
/// that cannot be written leaves the framework running without a log.
pub fn init(home: &Path) {
    // Hosting itself, the framework logs before it attaches: the same file goes on.
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| start(home));
}

fn start(home: &Path) {
    let _ = std::fs::create_dir_all(home);
    let Ok(file) = std::fs::File::create(home.join(FILE)) else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(Mutex::new(file))
        .try_init();
}

/// Where `print` in an in-game function goes: this game's log. Once, at attach.
pub fn register_logger() {
    romevi_script_loader::register_logger(|resource, message| {
        tracing::info!("[{resource}] {message}")
    });
}
