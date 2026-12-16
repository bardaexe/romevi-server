// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The view as it was made before the players' part was encoded once (O-S3): encoded in full
//! to measure the room the entities have, then again to send. Kept for the tests alone, which
//! make every view both ways and compare the bytes (`Viewer::view`).
use romevi_session::{
    PlayerId, Transform, datagram,
    state::{MAX_VIEW, Packed, View},
};

use super::viewer::distance;
use super::{Candidate, ENTER_RADIUS, Header, LEAVE_RADIUS, MIN_ENTITY_ROOM, Viewer};

/// `Viewer::view_of` before O-S3, word for word but for `self`.
pub(super) fn view_of(
    viewer: &mut Viewer,
    at: Option<Transform>,
    (others, candidates): (&[(PlayerId, Option<Transform>)], &[Candidate]),
    header: Header,
    ack: u32,
) -> Vec<u8> {
    let mut listed: Vec<(f32, PlayerId, Option<Transform>)> = Vec::new();
    for (id, pose) in others {
        let Some(distance) = at.zip(*pose).map(|(at, pose)| distance(at, pose)) else {
            continue;
        };
        if distance <= ENTER_RADIUS || viewer.shown.contains(id) && distance <= LEAVE_RADIUS {
            listed.push((distance, *id, *pose));
        }
    }
    if listed.len() > MAX_VIEW {
        listed.select_nth_unstable_by(MAX_VIEW, |a, b| a.0.total_cmp(&b.0));
        listed.truncate(MAX_VIEW);
    }
    listed.sort_by(|a, b| a.0.total_cmp(&b.0));
    viewer.shown = listed.iter().map(|(_, id, _)| *id).collect();
    viewer.number = viewer.number.wrapping_add(1).max(1);
    let base = (ack != 0).then(|| viewer.sent.get(ack)).flatten();
    let mut view = View {
        number: viewer.number,
        time: header.time,
        base: ack,
        ack: viewer.acked,
        revision: header.revision,
        epoch: header.epoch,
        players: listed
            .into_iter()
            .map(|(_, id, pose)| (id, pose.map(Packed::pack)))
            .collect(),
        entities: Vec::new(),
    };
    let room = datagram::CHUNK
        .saturating_sub(view.encode(base.as_ref()).len())
        .max(MIN_ENTITY_ROOM);
    view.entities = viewer.entities(at, candidates, base.as_ref(), room);
    viewer.sent.keep(view.number, view.seen(base.as_ref()));
    view.encode(base.as_ref())
}

/// Two viewers keep the same: the same view number, players and entities in view, waits, the
/// last sample decoded, and what the game knew after the newest view.
pub(super) fn same(a: &Viewer, b: &Viewer) -> bool {
    a.number == b.number
        && a.acked == b.acked
        && a.shown == b.shown
        && a.entities == b.entities
        && a.waited == b.waited
        && a.sent.get(a.number) == b.sent.get(b.number)
}
