// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Talking faces (`talking_faces`): while a player talks on voice, their face plays the game's own
//! talking clip, on their own ped in their game and on their stand-in in every game that plays their
//! voice. Nothing goes over the network for it: each game knows who talks from the voice it plays, so a face
//! tells nobody of speech they do not hear.
//!
//! The dead do not talk, and a face a resource animates is left to it (`crate::game::natives::faces`).
//! While the game's picture is recorded only those talk whose voice is in the recording ([`talkers`]), and
//! the recording begins once every other clip ran out ([`tick`]'s answer). A clip ends by itself, so
//! there is nothing to give back.

mod game;
mod turns;

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use romevi_session::PlayerId;
use serde_json::{Value, json};

use crate::game::natives::faces;
use crate::game::{Game, entity as handle, native};
use crate::world::registry;

use game::Played;
use turns::Turns;
pub(crate) use turns::Who;

/// The game system's setting.
const SYSTEM: &str = "talking_faces";

/// The faces' turns, and whether the game lacks the clip.
struct Faces {
    turns: Turns,
    /// This game has no such clip: nothing is asked again until the next server.
    missing: bool,
}

static FACES: Mutex<Faces> = Mutex::new(Faces {
    turns: Turns::new(),
    missing: false,
});

/// Whose faces talk: the local player's while their speech goes out (`me`), and those of the players whose
/// speech plays (`others`). Each comes with whether that speech goes into a recording of the game: while
/// the game's picture is recorded (`films`), nobody else's mouth moves, as the recording would show that
/// they spoke.
pub(crate) fn talkers(me: Option<bool>, others: &[(u64, bool)], films: bool) -> Vec<Who> {
    let shown = |recorded: bool| recorded || !films;
    let me = me.filter(|recorded| shown(*recorded)).map(|_| Who::Me);
    let others = others
        .iter()
        .filter(|(_, recorded)| shown(*recorded))
        .map(|(id, _)| Who::Other(PlayerId::new(*id)));
    me.into_iter().chain(others).collect()
}

/// Once a frame, after the stand-ins' step: the faces of `talkers` ([`talkers`]). Whether every face is
/// still.
pub(crate) fn tick(game: &Game, in_world: bool, talkers: &[Who], now: Instant) -> bool {
    let mut faces = FACES.lock().unwrap_or_else(PoisonError::into_inner);
    let on = crate::platform::features::current().is_some_and(|features| features.system(SYSTEM));
    if !in_world || !on || faces.missing {
        faces.turns.nobody();
        return faces.turns.still(now);
    }
    for who in faces.turns.due(talkers, now) {
        let Some(ped) = face(game, who, now) else {
            continue;
        };
        match game::play(game, &ped) {
            Played::Started => faces.turns.started(who, now),
            // Asked again next frame.
            Played::Loading => {}
            Played::Missing => {
                tracing::info!(
                    "talking faces: this game has no {} clips, so faces stay still",
                    turns::DICTIONARY
                );
                faces.missing = true;
                break;
            }
        }
    }
    faces.turns.still(now)
}

/// The ped whose face may talk: the local player's, or another player's stand-in once it is made. None of
/// the dead, and none a resource animates.
fn face(game: &Game, who: Who, now: Instant) -> Option<Value> {
    let ped = match who {
        Who::Me => game.ped(),
        Who::Other(player) => registry::stand_in(player)
            .filter(|guid| game.valid(*guid))
            .map(handle),
    }?;
    let dead = game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)]);
    (!dead && !faces::is_a_scripts(&ped, now)).then_some(ped)
}

/// Forget the turns (a reconnect or another server): the clips end by themselves.
pub(crate) fn clear() {
    let mut faces = FACES.lock().unwrap_or_else(PoisonError::into_inner);
    faces.turns.nobody();
    faces.missing = false;
    faces::clear();
}

/// Whether anything of a server is still kept.
pub(crate) fn holds() -> bool {
    let kept = FACES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .turns
        .holds();
    kept || faces::holds()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_shows_no_mouth_of_a_voice_that_is_not_in_it() {
        const ALLOWS: u64 = 1;
        const REFUSES: u64 = 2;
        let face = |id| Who::Other(PlayerId::new(id));
        let others = [(ALLOWS, true), (REFUSES, false)];
        assert_eq!(
            talkers(Some(false), &others, false),
            [Who::Me, face(ALLOWS), face(REFUSES)],
            "nobody records the picture: who is heard talks"
        );
        assert_eq!(talkers(Some(false), &others, true), [face(ALLOWS)]);
        assert_eq!(
            talkers(Some(true), &others, true),
            [Who::Me, face(ALLOWS)],
            "the player's own voice is in it"
        );
        // Without sound in the recording nobody's voice is.
        let silent = [(ALLOWS, false), (REFUSES, false)];
        assert_eq!(talkers(Some(false), &silent, true), []);
        assert_eq!(talkers(None, &[], true), []);
    }
}
