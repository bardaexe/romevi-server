// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `mod.log` in ROME VI's home: what the first DLL did at this start.

use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

const FILE: &str = "mod.log";

static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// Start this run's log in `home`, when the folder is there. It is not made here: in a program that is
/// no game runtime nothing is written to the disk.
pub fn start(home: &Path) {
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if log.is_none() && home.is_dir() {
        *log = std::fs::File::create(home.join(FILE)).ok();
    }
}

pub fn line(text: &str) {
    if let Some(file) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(file, "{text}");
    }
}
