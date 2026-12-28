// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the updater keeps between runs, in `updates/state.json`: which build is being tried, which
//! one was taken back and which could not be put in place.
use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

const FILE: &str = "state.json";
/// Written first and renamed, so a power cut leaves the old file or the new one.
const HALF: &str = "state.json.new";

/// A build and how often something was done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Counted {
    pub(crate) build: u64,
    pub(crate) times: u32,
}

impl Counted {
    /// One more for `build`, on top of `earlier` when that is of the same build.
    pub(crate) fn another(earlier: Option<Self>, build: u64) -> Self {
        let times = earlier
            .filter(|counted| counted.build == build)
            .map_or(0, |counted| counted.times);
        Self {
            build,
            times: times + 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    /// The last build that was put in place and ran.
    pub(crate) confirmed: Option<u64>,
    /// The build put in place that has not run yet, and its starts so far.
    pub(crate) trying: Option<Counted>,
    /// The build that put the newest one in place; none when it was one that kept no state.
    pub(crate) before: Option<u64>,
    /// The build that did not start and was taken back: only a newer one is installed.
    pub(crate) refused: Option<u64>,
    /// The build whose files could not be put in place.
    pub(crate) stuck: Option<Counted>,
}

impl State {
    /// What is kept in `folder`; nothing when there is no file or it cannot be read.
    pub(crate) fn read(folder: &Path) -> Self {
        fs::read(folder.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub(crate) fn write(&self, folder: &Path) -> io::Result<()> {
        let half = folder.join(HALF);
        fs::write(&half, serde_json::to_vec_pretty(self)?)?;
        fs::rename(half, folder.join(FILE))
    }

    /// Changes what is kept in `folder`; a folder that takes no file is said once per call.
    pub(crate) fn change(folder: &Path, change: impl FnOnce(&mut Self)) {
        let mut state = Self::read(folder);
        change(&mut state);
        if let Err(error) = state.write(folder) {
            warn!(
                "update",
                "could not write {}: {error}",
                folder.join(FILE).display()
            );
        }
    }
}
