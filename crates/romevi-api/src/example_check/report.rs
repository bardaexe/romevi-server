// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether every entry must have an example, and the report of a check.

/// Whether every class, function, method and hook must have an example, and no native's
/// example may be left `todo`. On since the examples were written (phase 7).
pub const COVERAGE: bool = true;

/// Ids that may go without an example for now, each because it cannot be shown honestly yet:
/// rule 12 of 10.1 says to leave such an entry out rather than guess.
pub(super) const WITHOUT_EXAMPLE: [&str; 1] = [
    // No control name or hash is documented yet, and rule 5 allows none.
    "ref:method/Player:DisableControls",
];

/// What the check found.
#[derive(Default)]
pub struct Report {
    /// Examples that break a rule, each with its file, id and title.
    pub problems: Vec<String>,
    /// Ids that must have an example and have none: `(the file it goes in, the id)`.
    pub missing: Vec<(String, String)>,
    /// Natives' examples still to be written: `(file, id)`.
    pub todo: Vec<(String, String)>,
    /// Examples checked.
    pub checked: usize,
}

impl Report {
    /// The problems as one error, if any; with [`COVERAGE`] on, missing and todo ids too.
    pub fn result(&self) -> anyhow::Result<()> {
        let mut lines = self.problems.clone();
        if COVERAGE {
            lines.extend(
                self.missing
                    .iter()
                    .map(|(file, id)| format!("{file}: `{id}` has no example")),
            );
            lines.extend(
                self.todo
                    .iter()
                    .map(|(file, id)| format!("{file}: the example of `{id}` is still todo")),
            );
        }
        if lines.is_empty() {
            return Ok(());
        }
        anyhow::bail!(
            "the examples break the brief (docs/design/SCRIPT-API.md, section 10) ({} problems):\n- {}",
            lines.len(),
            lines.join("\n- ")
        )
    }

    /// One line for the end of a run.
    pub fn summary(&self) -> String {
        let coverage = if COVERAGE {
            "coverage is on".to_owned()
        } else {
            format!(
                "coverage is off (COVERAGE in crates/romevi-api/src/example_check/report.rs): {} ids have no \
                 example and {} natives' examples are todo; `cargo run -p romevi-api -- --missing` \
                 lists them",
                self.missing.len(),
                self.todo.len()
            )
        };
        format!("{} examples follow the brief; {coverage}", self.checked)
    }
}
