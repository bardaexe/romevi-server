// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Copies of all the server keeps: the profiles and the server's keys, the world with the
//! players' money and vehicles, `Storage`, the resources' files, and the resources' tables in
//! whichever database they are. Each is one zip in the backup folder ([`archive`]), made while
//! the server runs ([`local`], [`remote`]).
//!
//! A backup is put back only while the server is stopped ([`restore`]): a running one notes which
//! ([`Backups::restore_at_next_start`]) and its next start does it before it opens anything, after
//! a copy of what is there now.
//!
//! Not in a backup: the settings and secrets, the resources themselves, recordings, and what the
//! server can fetch or make again.

use serde::{Deserialize, Serialize};
use std::time::SystemTime;

mod archive;
mod local;
mod private;
mod reading;
mod remote;
mod restore;
mod room;
pub mod settings;
mod shelf;

pub use local::{Live, Places};
pub use restore::{restore_noted, restore_now};
pub(crate) use room::LittleMemory;
pub(crate) use settings::SETTINGS;
pub use shelf::Backups;

/// The folder of the resources' files (`Files` in scripts), beside the databases.
pub const FILES_FOLDER: &str = "files";

/// Why a backup was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// By the clock.
    Scheduled,
    /// Somebody asked for it. The server never removes one by itself.
    Manual,
    /// What was there before another backup was put back.
    BeforeRestore,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Manual => "manual",
            Self::BeforeRestore => "before-restore",
        }
    }
}

/// A backup, as `backup.json` in it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    /// The file's name without `.zip`.
    pub name: String,
    /// Unix seconds.
    pub made: u64,
    pub kind: Kind,
    pub note: String,
    /// The size of the file.
    #[serde(default)]
    pub bytes: u64,
    pub server_build: String,
    /// The word of the database the resources' tables were in.
    pub database: String,
    /// The resources' tables, and all their rows.
    pub tables: u64,
    pub rows: u64,
    /// What the database holds and the backup does not.
    pub left_out: Vec<String>,
}

impl Backup {
    /// `1.2 MiB, 4 tables with 210 rows (sqlite)` and the note.
    pub fn about(&self) -> String {
        let note = match self.note.is_empty() {
            true => String::new(),
            false => format!(" · {}", self.note),
        };
        format!(
            "{}, {} tables with {} rows ({}){note}",
            size(self.bytes),
            self.tables,
            self.rows,
            self.database
        )
    }
}

/// A backup being read from beginning to end.
#[derive(Clone, Debug, Serialize)]
pub struct Reading {
    pub name: String,
    /// Whether the next start puts it back once it is found whole.
    pub restore: bool,
}

/// The backup under way.
#[derive(Clone, Debug, Serialize)]
pub struct Running {
    pub kind: Kind,
    /// Unix seconds.
    pub began: u64,
    pub step: &'static str,
}

/// How the last backup went, or the last reading of one.
#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    /// Unix seconds.
    pub at: u64,
    /// The backup, if there is one.
    pub name: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct State {
    pub running: Option<Running>,
    pub reading: Option<Reading>,
    /// How the last reading went; none while the next goes on.
    pub read: Option<Outcome>,
    /// Since the server started.
    pub last: Option<Outcome>,
    /// When the next one by the clock is due, in Unix seconds.
    pub next: Option<u64>,
    /// The backup the next start puts back.
    pub restore: Option<String>,
}

/// Unix seconds now.
pub(crate) fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// A size for people.
pub fn size(bytes: u64) -> String {
    const STEP: f64 = 1024.0;
    let mut size = bytes as f64;
    for unit in ["bytes", "KiB", "MiB"] {
        if size < STEP {
            return match unit {
                "bytes" => format!("{bytes} bytes"),
                _ => format!("{size:.1} {unit}"),
            };
        }
        size /= STEP;
    }
    format!("{size:.1} GiB")
}

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod tests;
