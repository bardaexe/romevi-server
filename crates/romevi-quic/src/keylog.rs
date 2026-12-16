// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `ROMEVI_KEYLOGFILE`: TLS secrets appended in the NSS key log format, which Wireshark reads to
//! decrypt QUIC. An own variable, so a machine-wide browser setting never turns it on.

use std::{
    fmt,
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// The environment variable naming the key log file.
pub const VARIABLE: &str = "ROMEVI_KEYLOGFILE";

/// The key log file named by `ROMEVI_KEYLOGFILE`, if the variable is set and not empty.
pub fn path() -> Option<PathBuf> {
    std::env::var_os(VARIABLE)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The one warning a process logs when the key log is on.
pub fn warning(path: &Path) -> String {
    format!(
        "TLS keys are written to {}; anyone with that file can read this server's traffic",
        path.display()
    )
}

/// A `rustls::KeyLog` appending to one file. Lines are written whole; errors are ignored (the
/// key log is a debugging aid and never stops a connection).
pub(crate) struct KeyLogFile {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl KeyLogFile {
    pub(crate) fn open(path: &Path) -> Arc<Self> {
        let file = OpenOptions::new().append(true).create(true).open(path).ok();
        Arc::new(Self {
            path: path.to_path_buf(),
            file: Mutex::new(file),
        })
    }
}

impl fmt::Debug for KeyLogFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyLogFile")
            .field("path", &self.path)
            .finish()
    }
}

impl rustls::KeyLog for KeyLogFile {
    fn log(&self, label: &str, client_random: &[u8], secret: &[u8]) {
        let mut line =
            String::with_capacity(label.len() + 2 + 2 * (client_random.len() + secret.len()));
        line.push_str(label);
        line.push(' ');
        crate::trust::push_hex(&mut line, client_random);
        line.push(' ');
        crate::trust::push_hex(&mut line, secret);
        line.push('\n');
        let mut file = self
            .file
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(file) = file.as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }
}
