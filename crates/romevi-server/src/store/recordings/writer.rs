// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One recording being written: its `.part` file, appended to part by part, renamed when it
//! ends.

use anyhow::Context;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// A recording under way.
#[derive(Debug)]
pub(crate) struct Writer {
    file: File,
    part: PathBuf,
    done: PathBuf,
    /// Its name with its extension.
    whole: String,
    bytes: u64,
}

impl Writer {
    /// A new file at `part`, to become `done`; never one that exists.
    pub(super) fn create(part: PathBuf, done: PathBuf, whole: String) -> anyhow::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .with_context(|| format!("`{whole}`"))?;
        Ok(Self {
            file,
            part,
            done,
            whole,
            bytes: 0,
        })
    }

    /// Its name with its extension.
    pub(crate) fn name(&self) -> &str {
        &self.whole
    }

    /// The bytes written so far.
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The next part.
    pub(crate) fn append(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.file.write_all(bytes)?;
        self.bytes += bytes.len() as u64;
        Ok(())
    }

    /// The recording ended: its file takes its name. False when nothing was written (the file
    /// goes) or it could not be renamed (it stays as `.part`, renamed at the next start).
    pub(crate) fn finish(self) -> bool {
        // Not waited for on the disk: the scripts' thread ends recordings.
        drop(self.file);
        if self.bytes == 0 {
            let _ = fs::remove_file(&self.part);
            return false;
        }
        fs::rename(&self.part, &self.done).is_ok()
    }

    /// The recording never started: its file goes.
    pub(crate) fn discard(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.part);
    }
}
