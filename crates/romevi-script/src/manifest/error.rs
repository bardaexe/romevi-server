// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A manifest's mistake, with the line it is on.

use super::*;
use std::fmt;

/// Why a manifest cannot be used: the line, when known, and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    /// The manifest's file name: `manifest.pluto` or `manifest.lua`.
    pub file: &'static str,
    pub line: Option<usize>,
    pub message: String,
}

impl ManifestError {
    pub(super) fn new(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            file: FILE_BEFORE,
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

pub(super) fn note(line: Option<usize>, message: String) -> String {
    match line {
        Some(line) => format!("{FILE_BEFORE} line {line}: {message}"),
        None => format!("{FILE_BEFORE}: {message}"),
    }
}

/// An error from running the manifest `file`, as a line and a message.
pub(super) fn located(error: &mlua::Error, file: &'static str) -> ManifestError {
    let text = match error {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return located(cause, file),
        mlua::Error::MemoryError(_) => {
            return ManifestError::new(None, "the manifest uses too much memory");
        }
        other => other.to_string(),
    };
    if text.contains("resource instruction limit") || text.contains("cannot yield") {
        return ManifestError::new(
            None,
            "the manifest ran too long; it should only list files (a loop that never ends?)",
        );
    }
    // "manifest.pluto:4: syntax error near 'is'"
    let prefix = format!("{file}:");
    if let Some(rest) = text.split_once(&prefix).map(|(_, rest)| rest)
        && let Some((number, message)) = rest.split_once(':')
        && let Ok(line) = number.trim().parse::<usize>()
    {
        let message = message.trim();
        let message = if matches!(error, mlua::Error::SyntaxError { .. }) {
            format!("this is not valid Pluto: {message}")
        } else {
            message.to_owned()
        };
        return ManifestError::new(Some(line), message);
    }
    ManifestError::new(None, text)
}
