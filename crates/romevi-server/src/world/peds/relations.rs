// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relationship groups resources added, and how one feels about another.
use std::collections::BTreeMap;

use romevi_session::order::{Order, Relationships};

/// The relationship groups resources added, and how one feels about another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Relations {
    /// Groups by hash, with the name the game adds them by.
    pub groups: BTreeMap<u32, String>,
    /// (group, other) → relation, 0 companion to 5 hate.
    pub pairs: BTreeMap<(u32, u32), u8>,
}

impl Relations {
    /// The order every game gets: none while nothing is set.
    pub(crate) fn order(&self) -> Option<Order> {
        if self.groups.is_empty() && self.pairs.is_empty() {
            return None;
        }
        Some(Order::Relationships(Relationships {
            groups: self.groups.clone(),
            relations: self
                .pairs
                .iter()
                .map(|((group, other), relation)| (*relation, *group, *other))
                .collect(),
        }))
    }
}
