// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The first run of a build that was just put in place, and the way back when it does not start.
//!
//! A build is on trial from the moment it is put in place until it has run for
//! [`RUNS_FOR`] or was closed in the ordinary way. A run on trial that ends with an error takes
//! its files back and the build before runs again ([`go_back`]); so does the third start of a
//! build whose first two ended without a word (a crash of the whole program). The number is
//! remembered, and only a newer build is installed after that.
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, bail};

use super::apply::{PREVIOUS, replace, undo};
use super::stage::{in_place, remove};
use super::state::{Counted, State};

/// How long a build runs before it counts as one that starts.
pub(crate) const RUNS_FOR: Duration = Duration::from_secs(45);
/// How many starts of a build on trial may end without a word: one may be a power cut or a
/// process ended by hand.
const SILENT_STARTS: u32 = 2;
/// Where the files of a build that was taken back are kept.
const REFUSED: &str = "refused";

/// What this start is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// An ordinary one.
    Usual,
    /// The build has not run yet since it was put in place.
    Trial,
    /// The build did not come up in its starts before: [`go_back`].
    GoBack,
}

/// Counts this start of `program`, build `this`, and says what it is.
pub fn begin(folder: &Path, program: &Path, this: Option<u64>) -> Start {
    let Some(this) = this.filter(|this| in_place(folder) == Some(*this)) else {
        return Start::Usual;
    };
    let state = State::read(folder);
    if state.confirmed == Some(this)
        || !previous_program(folder, program).is_some_and(|p| p.is_file())
    {
        return Start::Usual;
    }
    let trying = Counted::another(state.trying, this);
    if state.refused == Some(this) || trying.times > SILENT_STARTS {
        return Start::GoBack;
    }
    State::change(folder, |state| state.trying = Some(trying));
    Start::Trial
}

/// Whether build `this` is on trial.
pub fn on_trial(folder: &Path, this: Option<u64>) -> bool {
    this.is_some() && State::read(folder).trying.map(|trying| trying.build) == this
}

/// Build `this` runs: its trial is over.
pub fn confirm(folder: &Path, this: u64) {
    State::change(folder, |state| {
        state.confirmed = Some(this);
        state.trying = None;
        state.stuck = None;
    });
}

/// This start ended for a reason that is not the build's (the portal did not answer): it does not
/// count.
pub fn not_its_fault(folder: &Path) {
    if State::read(folder).trying.is_some() {
        State::change(folder, |state| state.trying = None);
    }
}

/// Puts the files of the build before back in place of build `this`, which is not installed
/// again. Returns the number of the build before; none when that build kept no state.
pub fn go_back(folder: &Path, program: &Path, this: u64) -> anyhow::Result<Option<u64>> {
    let previous = folder.join(PREVIOUS);
    let directory = program.parent().context("the program's folder")?;
    if !previous_program(folder, program).is_some_and(|program| program.is_file()) {
        bail!(
            "the files of the build before are not in {}",
            previous.display()
        );
    }
    let refused = folder.join(REFUSED);
    remove(&refused)?;
    fs::create_dir_all(&refused)?;
    let mut names: Vec<PathBuf> = fs::read_dir(&previous)?
        .map(|entry| entry.map(|entry| PathBuf::from(entry.file_name())))
        .collect::<Result<_, _>>()?;
    // The program last: until then a start still finds a whole build.
    names.sort_by_key(|name| program.file_name() == Some(name.as_os_str()));
    let pairs: Vec<_> = names
        .into_iter()
        .map(|name| (previous.join(&name), name))
        .collect();
    let mut moved = Vec::new();
    if let Err(error) = replace(&pairs, directory, &refused, &mut moved) {
        undo(&moved);
        return Err(error.context("putting the build before back"));
    }
    let before = State::read(folder).before;
    State::change(folder, |state| {
        *state = State {
            refused: Some(this),
            ..State::default()
        }
    });
    Ok(before)
}

/// Where the program of the build before is kept.
fn previous_program(folder: &Path, program: &Path) -> Option<PathBuf> {
    let name: &OsStr = program.file_name()?;
    Some(folder.join(PREVIOUS).join(name))
}
