// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a person of this game can be written to. The game's own streets have people it keeps no
//! health record for and makes none for when asked; setting their health faults. A copy that is such a
//! person is left alone, and made anew when it stays so.

use romevi_game::hooks::{entity_address, sites};
use romevi_game::ped_records;
use serde_json::{Value, json};

use std::time::{Duration, Instant};

use crate::game::{Game, native};

/// How long a copy without a record is left alone before it is made again. In five starts 27 to 46 people
/// of the streets were found so in 90 seconds each, and of those watched for three seconds one in 27 got
/// a record: waiting longer only shows a person who stands idle before the new one takes their place.
const PATIENCE: Duration = Duration::from_millis(250);

/// What to do with a copy this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Now {
    Write,
    /// Nothing is asked of it.
    Leave,
    /// It stayed so for [`PATIENCE`].
    Remake,
}

/// What to do with a copy that can be written to or not (`whole`), given since when it could not.
pub(super) fn now(whole: bool, since: &mut Option<Instant>, now: Instant) -> Now {
    if whole {
        *since = None;
        return Now::Write;
    }
    let first = *since.get_or_insert(now);
    if now.saturating_duration_since(first) < PATIENCE {
        Now::Leave
    } else {
        Now::Remake
    }
}

/// Whether the game keeps a health record for the person `guid`; `None` when it cannot be read.
fn has_health(game: &Game, guid: u128) -> Option<bool> {
    let image = game.image();
    // SAFETY: from the features' tick, inside the framework's script scope on the game's main thread.
    let address = unsafe { entity_address(image, guid) }?;
    ped_records::has_health(image, image.at(sites::COMPONENTS), address)
}

/// Whether the person `guid` (`ped`) can be written to now. One without a health record is given
/// `max_health`, which has the game make the record. One that cannot be read counts as any person.
pub(super) fn whole(game: &Game, guid: u128, ped: &Value, max_health: i64) -> bool {
    if has_health(game, guid) != Some(false) {
        return true;
    }
    game.run(
        native!("SET_PED_MAX_HEALTH"),
        &[ped.clone(), json!(max_health)],
    );
    has_health(game, guid) != Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_without_records_is_left_alone_and_then_made_again() {
        let mut since = None;
        let start = Instant::now();
        assert_eq!(now(true, &mut since, start), Now::Write);
        assert_eq!(now(false, &mut since, start), Now::Leave);
        assert_eq!(now(false, &mut since, start + PATIENCE), Now::Remake);
        // Written to again in between: the wait starts anew.
        assert_eq!(now(true, &mut since, start + PATIENCE), Now::Write);
        assert_eq!(now(false, &mut since, start + PATIENCE), Now::Leave);
    }
}
