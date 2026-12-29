// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of the functions resources run (`profiler start`, the owner's panel): what is
//! under way, what the last one showed, and its file. The resources' thread starts and ends them
//! (`host::profiling`); the file is written on a thread of its own, so no player waits for the disk.

use super::figures::Figures;
use romevi_script::recording::{self, FunctionCost, ResourceRecording};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{Arc, PoisonError, RwLock},
};

/// The folder of the recordings, beside server.toml.
pub(crate) const FOLDER: &str = "profiles";
/// The functions a recording's summary names.
const SUMMARY: usize = 20;

/// How long a recording lasts when nobody says, and the least and the most, in seconds.
pub(crate) const SECONDS: u32 = 30;
pub(crate) const SECONDS_RANGE: std::ops::RangeInclusive<u32> = 1..=300;

/// What the resources' thread is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
    /// Record a resource (none: every one that runs) for so many seconds.
    Start {
        resource: Option<String>,
        seconds: u32,
    },
    Stop,
}

impl Wish {
    /// A recording of `resource` for `seconds`, or why not.
    pub(crate) fn start(resource: Option<String>, seconds: Option<u32>) -> Result<Self, String> {
        let seconds = seconds.unwrap_or(SECONDS);
        if !SECONDS_RANGE.contains(&seconds) {
            return Err(format!(
                "a recording lasts {} to {} seconds",
                SECONDS_RANGE.start(),
                SECONDS_RANGE.end()
            ));
        }
        Ok(Self::Start { resource, seconds })
    }

    /// The status, `now` before it, that this makes when nothing stands against it.
    pub(crate) fn expected(&self, now: ProfileStatus) -> ProfileStatus {
        match self {
            Self::Start { resource, seconds } => ProfileStatus {
                running: true,
                resource: resource.clone(),
                seconds: *seconds,
                ..ProfileStatus::default()
            },
            Self::Stop => now,
        }
    }
}

/// The recording under way or, when none is, the last one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStatus {
    pub running: bool,
    /// The one resource recorded; none: all.
    pub resource: Option<String>,
    /// How long it was asked to last.
    pub seconds: u32,
    /// The name of the last recording's file in the server's `profiles` folder, once written.
    pub file: Option<String>,
    /// The last recording's functions that ran longest themselves.
    pub summary: Vec<FunctionCost>,
    /// Why the last recording has no file.
    pub error: Option<String>,
}

/// What the resources' thread publishes for the console and the panel.
#[derive(Default)]
pub(crate) struct Published {
    figures: RwLock<Arc<Figures>>,
    status: RwLock<ProfileStatus>,
}

impl Published {
    pub(crate) fn figures(&self) -> Arc<Figures> {
        Arc::clone(&self.figures.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub(super) fn set_figures(&self, figures: Arc<Figures>) {
        *self.figures.write().unwrap_or_else(PoisonError::into_inner) = figures;
    }

    pub(crate) fn status(&self) -> ProfileStatus {
        self.status
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Changes the status; what it is now.
    pub(super) fn change(&self, change: impl FnOnce(&mut ProfileStatus)) -> ProfileStatus {
        let mut status = self.status.write().unwrap_or_else(PoisonError::into_inner);
        change(&mut status);
        status.clone()
    }
}

/// The summary of `recordings`.
pub(super) fn summary(recordings: &[ResourceRecording]) -> Vec<FunctionCost> {
    recording::costliest(recordings, SUMMARY)
}

/// The name of a recording that ends now: its local time.
pub(super) fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// Where the recordings of a server go whose server.toml is in `directory`.
pub(super) fn folder(directory: Option<&PathBuf>) -> PathBuf {
    directory.map_or_else(|| PathBuf::from(FOLDER), |base| base.join(FOLDER))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_has_a_length_within_the_bounds() {
        assert_eq!(
            Wish::start(None, None),
            Ok(Wish::Start {
                resource: None,
                seconds: SECONDS
            })
        );
        assert!(Wish::start(None, Some(0)).is_err());
        assert!(Wish::start(None, Some(301)).is_err());
        assert!(Wish::start(Some("bank".into()), Some(300)).is_ok());
    }
}
