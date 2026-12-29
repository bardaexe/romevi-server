// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What other parts of the server give the panel, behind small interfaces: the console's answers,
//! the backups and the resources' figures. One that is not in this server is none, and the page
//! says so; nothing is made up in its place.
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::app::Hub;
use crate::panel::order::{Outcome, Refusal};

/// What a console line answered.
pub(crate) struct Ran {
    pub(crate) ok: bool,
    pub(crate) lines: Vec<String>,
}

/// Runs console lines for someone and gives back what they answer.
pub(crate) trait Console: Send + Sync {
    fn run(&self, who: &str, line: &str) -> Ran;
}

/// The databases' backups.
pub(crate) trait Backups: Send + Sync {
    /// `{ "backups": [...], "state": {...} }`.
    fn list(&self) -> Outcome;
    /// Begins one; it goes on by itself.
    fn make(&self, note: &str) -> Outcome;
    fn remove(&self, name: &str) -> Outcome;
    /// Notes that the next start puts `name` back.
    fn restore(&self, name: &str) -> Outcome;
    /// Takes that back.
    fn cancel(&self) -> Outcome;
    /// The file of the backup `name`; no other name gives one.
    fn path(&self, name: &str) -> Result<PathBuf, Refusal>;
}

/// The resources' time, memory and traffic, and recordings of what their functions cost.
pub(crate) trait Figures: Send + Sync {
    fn now(&self) -> Value;
    fn start(&self, resource: Option<&str>, seconds: Option<u32>) -> Outcome;
    fn stop(&self) -> Outcome;
    fn status(&self) -> Outcome;
}

/// The parts this server has.
#[derive(Default)]
pub(crate) struct Parts {
    pub(crate) console: Option<Box<dyn Console>>,
    pub(crate) backups: Option<Box<dyn Backups>>,
    pub(crate) figures: Option<Box<dyn Figures>>,
}

impl Parts {
    /// What the server behind `hub` has: none of the three yet.
    pub(crate) fn of(_hub: &Arc<Hub>) -> Self {
        Self::default()
    }

    /// The names of those there, as the page reads them.
    pub(crate) fn names(&self) -> Vec<&'static str> {
        [
            ("console", self.console.is_some()),
            ("backups", self.backups.is_some()),
            ("figures", self.figures.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, there)| there.then_some(name))
        .collect()
    }
}

/// The answer for a part that is not there.
pub(crate) fn not_here(what: &str) -> Refusal {
    Refusal::unavailable(format!("this server's build does not have {what} yet"))
}
