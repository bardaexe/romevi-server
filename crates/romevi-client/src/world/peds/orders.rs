// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's relationship table read, what to ask it and what
//! to report taken.

use romevi_session::entity::{PedSupport, Report};
use romevi_session::packet::ToServer;

use super::copies::{PEDS, Peds};

/// The server's relationship table: its groups' hashes, and `(relation, group, other)`.
pub(super) type Relations = (Vec<u32>, Vec<(u8, u32, u32)>);

/// The server's relationship table, from its order.
pub(crate) fn read_relations(order: &romevi_session::Order) -> Option<Relations> {
    let romevi_session::Order::Relationships(table) = order else {
        return None;
    };
    // The groups' hashes, in order and each once.
    let groups: Vec<u32> = table.groups.keys().copied().collect();
    Some((groups, table.relations.clone()))
}

/// The session thread's share: the server's relationship table.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    super::skins::orders(received);
    let Some(relations) = received.iter().rev().find_map(read_relations) else {
        return;
    };
    if let Ok(mut peds) = PEDS.lock() {
        peds.relations = Some(relations);
    }
}

/// What this game can do with shared peds (`knock_down`: make one fall), told to the server
/// once a session.
pub(super) fn tell_support(peds: &mut Peds, knock_down: bool) {
    if !peds.support_told {
        peds.support_told = true;
        peds.outgoing
            .push(ToServer::PedSupport(PedSupport { knock_down }));
    }
}

/// For the session thread: the tasks that ended here, and what this game can do with peds.
pub(crate) fn requests() -> Vec<ToServer> {
    PEDS.lock()
        .map(|mut peds| std::mem::take(&mut peds.outgoing))
        .unwrap_or_default()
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
        peds.support_told = false;
    }
    super::skins::clear();
}
