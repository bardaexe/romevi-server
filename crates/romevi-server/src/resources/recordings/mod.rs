// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' recordings of players under way, shared by the resource host (which orders them,
//! ends them and tells the scripts) and the capture streams (which write their parts,
//! `net::capture`). The files are the store's (`store::recordings`); the limits the world's rules
//! (`world::recordings`), with the owner's settings ([`settings`]).
//!
//! A recording waits for the game's answer once ordered; it is under way once the game says it
//! started, and only then are its parts kept. When it ends, its last parts may still be on their
//! way on the capture stream: they are kept for [`ENDING_GRACE`], then the file takes its name and
//! the scripts hear how it ended ([`Table::due`]).

mod parts;
mod settings;
mod table;

pub(crate) use settings::SETTINGS;
pub(crate) use table::Table;

use crate::store::recordings::{Format, Info};
use romevi_session::capture::Kind;
use romevi_session::screen::Video;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The folder in the server's data folder (`db/`) that holds every resource's recordings.
pub(crate) const FOLDER: &str = "recordings";
/// How long a recording's last parts may come after the game said it ended.
pub(crate) const ENDING_GRACE: Duration = Duration::from_secs(3);
/// How long the game has to answer an order: the player's prompt waits a minute.
pub(crate) const START_PATIENCE: Duration = Duration::from_secs(90);
/// How long the game has to end a recording the server stopped before it is ended here.
pub(crate) const STOP_PATIENCE: Duration = Duration::from_secs(10);

/// What became of a recording, for the scripts.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Done {
    /// It never started, and why.
    Refused {
        id: u64,
        resource: String,
        why: String,
    },
    /// It started and ended: why (`stopped`, `player`, `revoked`, `hidden`, `slow`, `left`,
    /// `full`, `failed`), and its file, when anything was kept.
    Ended {
        id: u64,
        resource: String,
        reason: &'static str,
        file: Option<Info>,
    },
}

/// What happened to a part from a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    /// Kept.
    Yes,
    /// Kept: the first part of a screen recording, which names its codec.
    First(romevi_session::mp4::Codec),
    /// Not of a recording this seat has under way: dropped.
    Unknown,
    /// Refused, and the recording ends (its room is full, the part is broken, the disk failed).
    Ended,
}

/// The table, shared.
pub(crate) type Shared = Arc<Mutex<Table>>;

pub(crate) fn lock(shared: &Shared) -> MutexGuard<'_, Table> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a recording is of: the player's voice, or their screen with its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Voice,
    Screen(Video),
}

impl Of {
    /// The kind of capture the player allows it as.
    pub(crate) fn kind(self) -> Kind {
        match self {
            Of::Voice => Kind::Microphone,
            Of::Screen(_) => Kind::Screen,
        }
    }

    /// The file format it is written as.
    pub(crate) fn format(self) -> Format {
        match self {
            Of::Voice => Format::Voice,
            Of::Screen(_) => Format::Screen,
        }
    }

    /// The picture, for a recording of the screen.
    pub(crate) fn video(self) -> Option<Video> {
        match self {
            Of::Voice => None,
            Of::Screen(video) => Some(video),
        }
    }
}

#[cfg(test)]
mod tests;
