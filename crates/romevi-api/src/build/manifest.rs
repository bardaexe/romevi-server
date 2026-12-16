// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The manifest's keys.

use super::*;
use crate::{
    docs::Loaded,
    facts::Facts,
    model::{self},
};
use std::collections::BTreeSet;

pub(super) fn manifest(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> Vec<model::ManifestKey> {
    let mut list = Vec::new();
    let mut covered = BTreeSet::new();
    for file in files {
        for doc in &file.doc.manifest {
            for name in std::iter::once(&doc.name).chain(&doc.aliases) {
                covered.insert(name.clone());
                if !facts.manifest_keys.contains(&name.as_str()) {
                    problems.add(format!(
                        "{}: manifest key `{name}` is described, but manifests do not read it",
                        file.path
                    ));
                }
            }
            list.push(model::ManifestKey {
                id: format!("ref:manifest/{}", doc.name),
                name: doc.name.clone(),
                aliases: doc.aliases.clone(),
                status: "read".into(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                takes: doc.takes.clone(),
                example: Some(doc.example.clone()),
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
    }
    for name in &facts.manifest_keys {
        if !covered.contains(*name) {
            problems.add(format!(
                "manifests read `{name}`, which no [[manifest]] describes: add it to \
                 crates/romevi-script/src/manifest.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}
