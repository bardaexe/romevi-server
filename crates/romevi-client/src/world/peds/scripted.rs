// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared ped the script of the street event this game hosts moves (`crate::world::events`): the
//! framework reads it for the report and leaves everything else to the script.

use std::time::Instant;

use romevi_session::entity::{self, PedDetail, Report, ped};

use crate::game::{Game, entity as handle};

use super::copies::Copy;
use super::tick::{Shown, read_back, renew, report};

/// Whether the event's script moves the copy now. Once the event is over, the copy is this game's to
/// simulate like any other from where it stands: it is taken over, not put anywhere.
pub(super) fn moves(copy: &mut Copy, shared: &entity::Shared, simulating: bool) -> bool {
    if copy.scripted && !shared.event {
        copy.scripted = false;
        copy.simulating = None;
    }
    copy.scripted && simulating
}

/// One the script moves: it is only read for the report, killed when the server says it died, and put
/// somewhere only when a resource moved it (a later generation than the one it was taken in).
pub(super) fn follow(
    game: &Game,
    copy: &mut Copy,
    (shared, detail, guid): (&entity::Shared, &PedDetail, u128),
    reports: &mut Vec<Report>,
) {
    let this = Shown {
        shared,
        detail,
        guid,
        ped: handle(guid),
        simulating: true,
        dead: shared.body.flags & ped::DEAD != 0,
        settled: copy.settling.due(guid, Instant::now(), true),
    };
    copy.simulating = Some(true);
    if copy.generation == 0 {
        copy.generation = shared.generation;
    }
    renew(game, copy, &this);
    let state = read_back(game, copy, &this);
    report(copy, shared.id, state, reports);
}
