// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's relationship table read, what to ask it and what
//! to report taken.

use romevi_session::entity::Report;
use romevi_session::packet::ToServer;

use super::copies::PEDS;
use super::relations::Wanted;

/// The server's relationship table, from its order. An empty one is a table too: what this
/// game applied is put back.
pub(crate) fn read_relations(order: &romevi_session::Order) -> Option<Wanted> {
    let romevi_session::Order::Relationships(table) = order else {
        return None;
    };
    // The groups' hashes, in order and each once; one without a name is the game's own.
    let groups = table
        .groups
        .iter()
        .map(|(hash, name)| (*hash, !name.is_empty()))
        .collect();
    Some(Wanted {
        groups,
        pairs: table.relations.clone(),
    })
}

/// The session thread's share: the server's relationship table.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    super::skins::orders(received);
    super::fights::orders(received);
    let Some(relations) = received.iter().rev().find_map(read_relations) else {
        return;
    };
    if let Ok(mut peds) = PEDS.lock() {
        peds.relations = Some(relations);
    }
}

/// For the session thread: the tasks that ended here.
pub(crate) fn requests() -> Vec<ToServer> {
    PEDS.lock()
        .map(|mut peds| std::mem::take(&mut peds.outgoing))
        .unwrap_or_default()
        .into_iter()
        .chain(super::fights::support())
        .collect()
}

/// For the session thread: the state of the peds this game simulates, as last read.
pub(crate) fn reports() -> Vec<Report> {
    PEDS.lock()
        .map(|peds| peds.reports.clone())
        .unwrap_or_default()
}

/// The session ended: that server's peds go with the next frame.
pub(crate) fn clear() {
    if let Ok(mut peds) = PEDS.lock() {
        peds.outgoing.clear();
        peds.reports.clear();
        peds.relations = None;
        peds.reset = true;
    }
    super::skins::clear();
    super::fights::clear();
}
