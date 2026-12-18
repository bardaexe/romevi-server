// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game tells the server about the running resources' assets (`assets.state`): where it
//! is and how many bytes it has of how many. Nothing else: no file names, no paths, no player
//! data. The server decides nothing from it by itself; resources read it (`Assets.GetState`).

use serde::{Deserialize, Serialize};

/// Where a player's game is with the assets of every running resource.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Nothing reported yet.
    #[default]
    Unknown,
    /// Downloading or giving files to the game.
    Downloading,
    /// Every asset this build can use is live in the game.
    Ready,
    /// Some assets apply only after the game restarts (a stock asset already loaded, or a name
    /// already given with other content).
    Restart,
    /// The game will not use the assets ([`Failure`] says why).
    Refused,
}

impl State {
    /// The state's word in scripts.
    pub fn word(self) -> &'static str {
        match self {
            State::Unknown => "unknown",
            State::Downloading => "downloading",
            State::Ready => "ready",
            State::Restart => "restart",
            State::Refused => "refused",
        }
    }
}

/// Why a game refused or could not finish the assets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Failure {
    /// The player's setting declined the download.
    Declined,
    /// Over a limit of the player's or of the format.
    Limit,
    /// A file did not match its hash or header.
    Hash,
    /// The disk is full or could not be written.
    Disk,
    /// This game build is not the one the loader knows: nothing is given to the game.
    Build,
}

impl Failure {
    /// The reason's word in scripts (`Assets.OnFailed`).
    pub fn word(self) -> &'static str {
        match self {
            Failure::Declined => "declined",
            Failure::Limit => "limit",
            Failure::Hash => "hash",
            Failure::Disk => "disk",
            Failure::Build => "build",
        }
    }
}

/// One `assets.state` report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub state: State,
    /// Bytes the game has of `total`.
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub total: u64,
    /// With [`State::Refused`]: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
}

impl Report {
    /// The report with what does not add up dropped: bytes above the total, a failure on a
    /// state that is not a refusal.
    pub fn checked(self) -> Self {
        Self {
            bytes: self.bytes.min(self.total),
            failure: self.failure.filter(|_| self.state == State::Refused),
            ..self
        }
    }
}
