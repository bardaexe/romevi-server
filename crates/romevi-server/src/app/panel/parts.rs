// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What other parts of the server give the panel, behind small interfaces: the console's answers,
//! the backups and the resources' figures. One that is not in this server is none, and the page
//! says so; nothing is made up in its place.
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::app::Hub;
use crate::app::profiling::ProfileStatus;
use crate::panel::order::{Outcome, Refusal};

/// What a console line answered.
pub struct Ran {
    pub ok: bool,
    pub lines: Vec<String>,
}

/// Runs console lines for someone and gives back what they answer. The console is above this
/// module, so the program that starts the server hands it in ([`super::PanelOptions`]).
pub trait Console: Send + Sync {
    fn run(&self, who: &str, line: &str) -> Ran;
}

/// The databases' backups.
pub(crate) trait Backups: Send + Sync {
    /// `{ "backups": [...], "state": {...} }`.
    fn list(&self) -> Outcome;
    /// Begins one; it goes on by itself.
    fn make(&self, note: &str) -> Outcome;
    fn remove(&self, name: &str) -> Outcome;
    /// Begins to read `name`; found whole, the next start puts it back.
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

/// The profiler, for the panel.
struct Profiler(Arc<Hub>);

impl Figures for Profiler {
    fn now(&self) -> Value {
        serde_json::to_value(&*self.0.resource_figures()).unwrap_or_default()
    }

    fn start(&self, resource: Option<&str>, seconds: Option<u32>) -> Outcome {
        told(self.0.profile_start(resource.map(str::to_owned), seconds))
    }

    fn stop(&self) -> Outcome {
        told(self.0.profile_stop())
    }

    fn status(&self) -> Outcome {
        told(Ok(self.0.profile_status()))
    }
}

fn told(status: Result<ProfileStatus, String>) -> Outcome {
    let status = status.map_err(Refusal::failed)?;
    serde_json::to_value(status).map_err(|why| Refusal::failed(why.to_string()))
}

/// The parts this server has.
#[derive(Default)]
pub(crate) struct Parts {
    pub(crate) console: Option<Box<dyn Console>>,
    pub(crate) backups: Option<Box<dyn Backups>>,
    pub(crate) figures: Option<Box<dyn Figures>>,
}

impl Parts {
    /// What the server behind `hub` has, with the `console` it was handed.
    pub(crate) fn of(hub: &Arc<Hub>, console: Box<dyn Console>) -> Self {
        let backups = hub.backups().map(Arc::clone);
        Self {
            console: Some(console),
            backups: backups.map(|backups| Box::new(backups) as Box<dyn Backups>),
            figures: Some(Box::new(Profiler(Arc::clone(hub)))),
        }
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
