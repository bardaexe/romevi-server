// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference, put together from the code's facts and the doc files, and every way the two
//! disagree. A disagreement is never papered over: `build` fails, listing each one with the file
//! to change.
use crate::{
    docs::{self},
    facts::Facts,
    model::Api,
};
use std::path::Path;

mod assemble;
mod commands;
mod events;
mod ids;
mod manifest;
mod settings;
#[cfg(test)]
mod tests;

use assemble::*;
use commands::*;
use events::*;
pub use ids::*;
use manifest::*;
use settings::*;

const SIDES: [&str; 2] = ["server", "ingame"];

/// Where problems are collected.
#[derive(Default)]
pub(crate) struct Problems(Vec<String>);

impl Problems {
    pub(crate) fn add(&mut self, text: String) {
        self.0.push(text);
    }

    #[cfg(test)]
    pub(crate) fn list(&self) -> &[String] {
        &self.0
    }
}

fn internal(name: &str) -> bool {
    name.split(['.', ':']).any(|part| part.starts_with("__"))
}

/// The reference as the code makes it, with the code's facts and the examples files it read.
pub struct Reference {
    pub api: Api,
    pub facts: Facts,
    pub examples: Vec<docs::LoadedExamples>,
}

/// The reference, with every examples file's examples attached (`example_check/` checks them).
pub fn build(root: &Path) -> anyhow::Result<Api> {
    Ok(reference(root, None)?.api)
}

/// The reference, with the examples of every examples file, or only of `only` when given.
pub fn reference(root: &Path, only: Option<&[std::path::PathBuf]>) -> anyhow::Result<Reference> {
    let facts = Facts::read(root)?;
    let files = docs::load(root)?;
    let examples = docs::load_examples(root, only)?;
    let natives = crate::natives::read(root)?;
    let api = assemble(&facts, &files, &examples, natives)?;
    Ok(Reference {
        api,
        facts,
        examples,
    })
}
