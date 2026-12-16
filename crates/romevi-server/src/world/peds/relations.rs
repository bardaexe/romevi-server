// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relationship groups resources added, and how one feels about another.
use std::collections::BTreeMap;

use romevi_session::resource::Event;
use serde_json::{Value, json};

use super::RELATIONSHIPS;

/// The relationship groups resources added, and how one feels about another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Relations {
    /// Groups by hash, with the name the game adds them by.
    pub groups: BTreeMap<u32, String>,
    /// (group, other) → relation, 0 companion to 5 hate.
    pub pairs: BTreeMap<(u32, u32), u8>,
}

impl Relations {
    /// The event every game gets: none while nothing is set.
    pub(crate) fn event(&self) -> Option<Event> {
        if self.groups.is_empty() && self.pairs.is_empty() {
            return None;
        }
        let groups: serde_json::Map<String, Value> = self
            .groups
            .iter()
            .map(|(hash, name)| (hash.to_string(), json!(name)))
            .collect();
        let relations: Vec<Value> = self
            .pairs
            .iter()
            .map(|((group, other), relation)| json!([relation, group, other]))
            .collect();
        Event::new(
            RELATIONSHIPS,
            vec![json!({"groups": groups, "relations": relations})],
        )
        .ok()
    }
}
