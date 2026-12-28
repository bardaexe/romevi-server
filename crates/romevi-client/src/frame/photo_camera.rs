// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The camera of a photo from a place, once a frame: what the pages' hold asks for
//! (`crate::pages::photo_hold`) is shown by the world (`crate::world::photo_camera`), and what the
//! world found is told back. The two do not know each other; this step carries the values between
//! them. Never while the player is out of the world or a spectator, or a resource holds their camera
//! above the map.

use std::time::Instant;

use crate::game::Game;
use crate::pages::photo_hold::{self, Place, Said};
use crate::world::photo_camera::{self, Shot};

/// Why there is no photo when the player left the world before it was taken.
const OUT_OF_THE_WORLD: &str = "the player left the world before the photo was taken";
/// Why there is no photo when the player became a spectator before it was taken.
const SPECTATING: &str = "the player became a spectator before the photo was taken";
/// Why there is no photo while a resource holds the player's camera above the map.
const ABOVE_THE_MAP: &str = "the player's camera is held above the map";

/// The photo's camera shown, kept or taken away, and what the world found told to the hold.
pub(super) fn tick(game: &Game, in_world: bool) {
    let spectating = crate::world::spectate::holds();
    let above = crate::world::sky::is_held();
    let unusable = if !in_world {
        Some(OUT_OF_THE_WORLD)
    } else if spectating {
        Some(SPECTATING)
    } else if above {
        Some(ABOVE_THE_MAP)
    } else {
        None
    };
    let now = Instant::now();
    let wanted = photo_hold::with(|hold| hold.camera(unusable, now));
    let said = photo_camera::tick(game, wanted.map(shot), spectating || above);
    photo_hold::with(|hold| ((), hold.camera_said(told(said))));
}

/// The hold's place as the world's shot.
fn shot(place: Place) -> Shot {
    Shot {
        from: place.from,
        look_at: place.look_at,
        field_of_view: place.field_of_view,
    }
}

/// What the world found, as the hold hears it.
fn told(said: photo_camera::Said) -> Said {
    match said {
        photo_camera::Said::Shown => Said::Shown,
        photo_camera::Said::Missing(why) => Said::Missing(why),
        photo_camera::Said::Gone => Said::Gone,
    }
}
