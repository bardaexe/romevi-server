// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference's events, from the code's and the doc files'.

use super::*;
use crate::{
    docs::Loaded,
    facts::Facts,
    model::{self},
};
use std::collections::BTreeSet;

pub(super) fn events(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> Vec<model::Event> {
    let mut list = Vec::new();
    let not_events: BTreeSet<&str> = files
        .iter()
        .flat_map(|f| f.doc.not_event.iter().map(|n| n.name.as_str()))
        .collect();
    for file in files {
        for doc in &file.doc.event {
            if !facts.events.contains(&doc.name) {
                problems.add(format!(
                    "{}: event `{}` is described, but no code raises or hears it",
                    file.path, doc.name
                ));
            }
            if !["resources", "game", "internal"].contains(&doc.audience.as_str()) {
                problems.add(format!(
                    "{}: event `{}` has audience `{}`",
                    file.path, doc.name, doc.audience
                ));
            }
            list.push(model::Event {
                id: format!("ref:event/{}", doc.name),
                name: doc.name.clone(),
                audience: doc.audience.clone(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                source: doc.source.clone(),
                args: doc.args.clone(),
                fields: doc.fields.clone(),
                since: doc.since.clone(),
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
        for not in &file.doc.not_event {
            if !facts.events.contains(&not.name) {
                problems.add(format!(
                    "{}: `{}` is listed as not an event, but the code no longer has it",
                    file.path, not.name
                ));
            }
        }
    }
    for name in &facts.events {
        if !list.iter().any(|e| &e.name == name) && !not_events.contains(name.as_str()) {
            problems.add(format!(
                "the code raises or hears `{name}`, which no [[event]] (or [[not_event]]) \
                 describes: add it to crates/romevi-server/src/events.api.toml"
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for event in &list {
        if !seen.insert(&event.name) {
            problems.add(format!("event `{}` is described twice", event.name));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}
