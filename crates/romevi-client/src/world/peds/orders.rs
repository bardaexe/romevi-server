// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's relationship table read, what to ask it and what
//! to report taken.

use romevi_session::entity::Report;
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;
use serde_json::Value;

use super::copies::PEDS;

pub(super) const RELATIONSHIPS: &str = "romevi:relationships";

/// The server's relationship table: its groups' hashes, and `(relation, group, other)`.
pub(super) type Relations = (Vec<u32>, Vec<(u8, u32, u32)>);

/// The server's relationship table, from its event.
pub(crate) fn read_relations(event: &Event) -> Option<Relations> {
    if event.name != RELATIONSHIPS {
        return None;
    }
    let body = event.args.first()?;
    let relations = body.get("relations")?.as_array()?;
    let mut groups: Vec<u32> = body
        .get("groups")
        .and_then(Value::as_object)
        .map(|groups| groups.keys().filter_map(|hash| hash.parse().ok()).collect())
        .unwrap_or_default();
    groups.sort_unstable();
    groups.dedup();
    Some((
        groups,
        relations
            .iter()
            .filter_map(|row| {
                let row = row.as_array()?;
                let number = |i: usize| row.get(i)?.as_u64();
                Some((
                    u8::try_from(number(0)?).ok()?,
                    u32::try_from(number(1)?).ok()?,
                    u32::try_from(number(2)?).ok()?,
                ))
            })
            .collect(),
    ))
}

/// The session thread's share: the server's relationship table.
pub(crate) fn orders(events: &[Event]) {
    let Some(relations) = events.iter().rev().find_map(read_relations) else {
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
}
