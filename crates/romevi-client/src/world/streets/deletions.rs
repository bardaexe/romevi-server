// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! This game's own deleted, and checked a second on.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::game::{Game, native};

use super::state::{Deleting, Streets, handle_value};
use super::tick::{Census, Framework};

/// A deletion is checked this long after.
pub(super) const CHECK_DELETION: Duration = Duration::from_secs(1);

/// What becomes of a deletion at a census: it went, it is the framework's own now (left
/// alone), it waits for its check, it is left alone after two tries, or it is made the
/// framework's and deleted again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Next {
    Gone,
    Spared,
    Wait,
    Stuck,
    Again,
}

/// A deletion at a census: `known`, the entity is the framework's own now; `gone`, the census
/// no longer finds it; `again`, it was deleted twice already; `due`, its check is due.
pub(super) fn second_try(known: bool, gone: bool, again: bool, due: bool) -> Next {
    if gone {
        Next::Gone
    } else if known {
        Next::Spared
    } else if !due {
        Next::Wait
    } else if again {
        Next::Stuck
    } else {
        Next::Again
    }
}

/// Delete one of the game's own, and check at a later census that it went.
pub(super) fn delete(game: &Game, streets: &mut Streets, handle: u32, guid: u128, now: Instant) {
    game.delete(guid);
    streets.deleting.insert(
        handle,
        Deleting {
            guid,
            since: now,
            again: false,
        },
    );
}

/// The deletions a second on: gone, or made the framework's and deleted again, or left alone.
/// One that is the framework's own by now (a stand-in or copy that was being made when it was
/// queued) is left alone.
pub(super) fn check_deletions(
    game: &Game,
    streets: &mut Streets,
    census: &Census,
    framework: &Framework,
    now: Instant,
) {
    let before = streets.deletions;
    let mut deleting = std::mem::take(&mut streets.deleting);
    deleting.retain(|handle, one| {
        let found = census.find(*handle);
        let known = found.is_some_and(|found| framework.has(found));
        let due = now.saturating_duration_since(one.since) >= CHECK_DELETION;
        match second_try(known, found.is_none(), one.again, due) {
            Next::Gone => {
                if one.again {
                    streets.deletions.again += 1;
                } else {
                    streets.deletions.first += 1;
                }
                false
            }
            Next::Spared => {
                streets.deletions.spared += 1;
                tracing::info!(
                    "streets: an entity queued for deletion is the framework's own now, or near a stand-in or copy being made; left alone"
                );
                false
            }
            Next::Wait => true,
            Next::Stuck => {
                streets.deletions.stuck += 1;
                streets.stuck.insert(*handle);
                false
            }
            Next::Again => {
                let entity = handle_value(one.guid);
                game.run(
                    native!("SET_ENTITY_AS_MISSION_ENTITY"),
                    &[entity, json!(true), json!(true)],
                );
                game.delete(one.guid);
                *one = Deleting {
                    since: now,
                    again: true,
                    ..*one
                };
                true
            }
        }
    });
    streets.deleting = deleting;
    let after = streets.deletions;
    if after.stuck != before.stuck
        || after.spared != before.spared
        || (after.again != before.again && after.again.is_power_of_two())
    {
        tracing::info!(
            "streets: deleted {} of the game's own at once, {} only once made the framework's, {} not at all (left alone), {} spared as the framework's own",
            after.first,
            after.again,
            after.stuck,
            after.spared
        );
    }
}

/// The server's refusal codes that mean this game's own goes: a resource's refusal, the limits,
/// another game's cell, a double.
const REFUSED_BY_RESOURCE: u32 = 4;
const REFUSED_LIMITS: u32 = 5;
const REFUSED_OTHER_CELL: u32 = 11;
const REFUSED_DOUBLE: u32 = 12;

/// Whether a refusal's code means this game's own goes: a resource's refusal (4), the limits
/// (5), another game's cell (11), a double (12). A car refused as driverless (14) stays: it is
/// not shared, and goes only if it keeps driving itself near the player (`super::ghosts`).
pub(super) fn deletes(code: u32) -> bool {
    matches!(
        code,
        REFUSED_BY_RESOURCE | REFUSED_LIMITS | REFUSED_OTHER_CELL | REFUSED_DOUBLE
    )
}

/// Whether a refusal's code means the shared streets have one there already, so this game's own
/// goes once a copy stands for it (`super::cover`): the limits (5), another game's cell (11), a
/// double (12). A resource's refusal (4) goes at once: nothing will stand for it.
pub(super) fn waits_for_copy(code: u32) -> bool {
    matches!(code, REFUSED_LIMITS | REFUSED_OTHER_CELL | REFUSED_DOUBLE)
}
