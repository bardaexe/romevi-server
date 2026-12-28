// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A manifest's mistake, with the line it is on.

use super::FILE;
use std::fmt;

/// Why a manifest cannot be used: the line, when known, and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    /// The manifest's file name: `manifest.toml`.
    pub file: &'static str,
    pub line: Option<usize>,
    pub message: String,
}

impl ManifestError {
    pub(super) fn new(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            file: FILE,
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = self.file;
        match self.line {
            Some(line) => write!(f, "{file}:{line}: {}", self.message),
            None => write!(f, "{file}: {}", self.message),
        }
    }
}

impl std::error::Error for ManifestError {}
