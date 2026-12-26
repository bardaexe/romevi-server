// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Talking faces (`talking_faces`): while a player talks on voice, their face plays the game's
//! own talking clips, on their own ped in their game and on their stand-in in every game that
//! hears them. Nothing goes over the network for it: each game knows who talks from the voice it
//! plays, and its own player from its microphone. A clip ends by itself, so a face that stops
//! talking goes back as the game has it once its clip runs out, and there is nothing to give back
//! when the player leaves the server.

mod game;
mod turns;

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use romevi_session::PlayerId;
use serde_json::Value;

use crate::game::{Game, entity as handle};
use crate::world::registry;

use game::Played;
use turns::{Playing, Who};

/// The game system's setting.
const SYSTEM: &str = "talking_faces";

/// The faces' turns, and whether the game lacks the clips.
struct Faces {
    playing: BTreeMap<Who, Playing>,
    /// This game has no dictionary of the clips: nothing is asked again until the next server.
    missing: bool,
}

static FACES: Mutex<Faces> = Mutex::new(Faces {
    playing: BTreeMap::new(),
    missing: false,
});

/// Once a frame, after the stand-ins' step. `me_talking`: the local player's speech goes out
/// now; `talkers`: the players this game heard just now.
pub(crate) fn tick(game: &Game, in_world: bool, me_talking: bool, talkers: &[u64], now: Instant) {
    let mut faces = FACES.lock().unwrap_or_else(PoisonError::into_inner);
    let on = crate::platform::features::current().is_some_and(|features| features.system(SYSTEM));
    if !in_world || !on || faces.missing {
        faces.playing.clear();
        return;
    }
    let who: Vec<Who> = me_talking
        .then_some(Who::Me)
        .into_iter()
        .chain(talkers.iter().map(|id| Who::Other(PlayerId::new(*id))))
        .collect();
    for (who, clip) in turns::due(&mut faces.playing, &who, now) {
        let played = face(game, who).map_or(Played::Loading, |ped| game::play(game, &ped, clip));
        match played {
            Played::Started => {}
            // Asked again next frame.
            Played::Loading => {
                faces.playing.remove(&who);
            }
            Played::Missing => {
                tracing::info!(
                    "talking faces: this game has no {} clips, so faces stay still",
                    turns::DICTIONARY
                );
                faces.missing = true;
                faces.playing.clear();
                return;
            }
        }
    }
}

/// The ped whose face talks: the local player's, or another player's stand-in once it is made.
fn face(game: &Game, who: Who) -> Option<Value> {
    match who {
        Who::Me => game.ped(),
        Who::Other(player) => registry::stand_in(player)
            .filter(|guid| game.valid(*guid))
            .map(handle),
    }
}

/// Forget the turns (a reconnect or another server): the clips end by themselves.
pub(crate) fn clear() {
    let mut faces = FACES.lock().unwrap_or_else(PoisonError::into_inner);
    faces.playing.clear();
    faces.missing = false;
}

/// Whether a face's turn is still kept.
pub(crate) fn holds() -> bool {
    !FACES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .playing
        .is_empty()
}
