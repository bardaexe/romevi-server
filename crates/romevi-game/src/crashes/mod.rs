// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's known crashes: where each faulted, why, how it is held and how it is checked.
//!
//! [`catalogue`] has the crashes the engine guards, the native checks and the script start
//! limit hold, and those left open; [`parts`] the crashes the guards put in by a near jump hold;
//! [`guarded`] the crashes the older guards hold; [`unguarded`] the crashes no guard holds,
//! which the framework does not reach or refuses, or which are still open. The four lists
//! together are [`crashes`]; [`known`] finds the crash at an offset for the framework's log, and
//! [`document`] writes the table `docs/framework/CRASHES.md` holds.

pub mod catalogue;
#[cfg(test)]
mod catalogue_tests;
pub mod guarded;
pub mod parts;
pub mod unguarded;

/// How a crash's fix is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// A stub test runs the guard's code.
    Stub,
    /// The framework's own tests cover it.
    Framework,
    /// Only a test in the game shows it.
    InGame,
    /// Nothing checks it.
    None,
}

/// Where a crash stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// A guard or a repair keeps the game running past it.
    Guarded,
    /// What leads to it is refused before it reaches the game.
    Refused,
    /// Not held here, and why.
    Skipped(&'static str),
    /// Still open.
    Open,
}

/// One known crash.
#[derive(Clone, Copy, Debug)]
pub struct Crash {
    pub id: &'static str,
    /// Where the game faulted, as offsets from the image base (none when it is not known in
    /// this build).
    pub offsets: &'static [u64],
    pub what: &'static str,
    pub cause: &'static str,
    /// How it was reached.
    pub reproduce: &'static str,
    /// The crash guard that holds it, by its name in the framework's log.
    pub guard: Option<&'static str>,
    pub check: Check,
    pub state: State,
}

/// The crash a fault at the address `at` is, in the game mapped at `base`, if it is known.
pub fn at(base: u64, at: u64) -> Option<&'static Crash> {
    at.checked_sub(base).and_then(known)
}

/// Every known crash, the catalogue's first.
pub fn crashes() -> impl Iterator<Item = &'static Crash> {
    catalogue::CRASHES
        .iter()
        .chain(parts::CRASHES.iter())
        .chain(guarded::CRASHES.iter())
        .chain(unguarded::CRASHES.iter())
}

/// The crash the game faulted at `offset` (from the image base) in, if it is known.
pub fn known(offset: u64) -> Option<&'static Crash> {
    crashes().find(|crash| crash.offsets.contains(&offset))
}

impl State {
    /// The state as the table shows it.
    pub fn text(self) -> String {
        match self {
            State::Guarded => "guarded".to_owned(),
            State::Refused => "refused".to_owned(),
            State::Skipped(why) => format!("skipped: {why}"),
            State::Open => "open".to_owned(),
        }
    }
}

impl Check {
    /// The check as the table shows it.
    pub fn text(self) -> &'static str {
        match self {
            Check::Stub => "stub test",
            Check::Framework => "framework test",
            Check::InGame => "in the game",
            Check::None => "none",
        }
    }
}

/// The offsets as the table shows them: `+0x...`, joined.
fn offsets(crash: &Crash) -> String {
    if crash.offsets.is_empty() {
        return "not known".to_owned();
    }
    crash
        .offsets
        .iter()
        .map(|offset| format!("`+{offset:#X}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The document `docs/framework/CRASHES.md` holds: every crash, one row each, then each
/// crash's cause and how it was reached.
pub fn document() -> String {
    let mut text = String::from(
        "# The game's known crashes\n\n\
         Written by `romevi-game`'s crash catalogue (`src/crashes/`): do not edit by hand. A \
         test compares this file with the catalogue; `ROMEVI_PIN_WRITE=1 cargo test -p \
         romevi-game crashes` writes it again. The framework's log names a crash of this table \
         when a native faults at one of its offsets.\n\n\
         | Crash | Where | What | Guard | Checked | State |\n\
         |---|---|---|---|---|---|\n",
    );
    for crash in crashes() {
        let guard = crash
            .guard
            .map_or_else(|| "none".to_owned(), |guard| format!("`{guard}`"));
        text.push_str(&format!(
            "| `{}` | {} | {} | {guard} | {} | {} |\n",
            crash.id,
            offsets(crash),
            crash.what,
            crash.check.text(),
            crash.state.text()
        ));
    }
    text.push_str("\n## Causes\n");
    for crash in crashes() {
        text.push_str(&format!(
            "\n**`{}`.** {} Reached: {}.\n",
            crash.id, crash.cause, crash.reproduce
        ));
    }
    text
}
