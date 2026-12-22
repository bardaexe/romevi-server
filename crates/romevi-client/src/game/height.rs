// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How tall the people the framework made stand (a look's `height`), in this game.
//!
//! The game keeps a scale for every ped and gives it with a native by the height in centimetres
//! (`_SET_PED_HEIGHT_IN_CENTIMETRES`): it scales the body drawn, its collision and what shots hit,
//! and the game's own movement, seats and cameras read it. The native takes the rows of the
//! game's height table only ([`romevi_session::LOOK_HEIGHTS`] are among them) and answers false for
//! any other. A ped that lies limp is left until it is up: the game sets the scale of a limp body
//! aside without applying it.
//!
//! What a person measures afterwards (`_GET_PED_HEIGHT`) is kept and read again now and then: when
//! the game gave the ped another height (a change of the player's ped hands on the old one's), it
//! is set again. Only peds the framework made are given a height, never the story character, so a
//! height goes with its ped; to take one away, the person is made again.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_game::outfit::Guid;
use serde_json::json;

use crate::game::{Game, entity, native};

/// Frames between two readings of what a person measures (a second at 60 frames a second).
pub(crate) const CHECK_EVERY: u64 = 60;
/// Two measures of one height differ by less than this (metres); two heights by five times it.
const SAME_HEIGHT: f32 = 0.01;

/// The game, as heights use it.
pub(crate) trait Measure {
    fn live(&mut self, ped: Guid) -> bool;
    /// The ped lies limp: its body is the ragdoll's.
    fn limp(&mut self, ped: Guid) -> bool;
    /// Give the ped this height; false when the game has no such height for it.
    fn set(&mut self, ped: Guid, centimetres: u16) -> bool;
    /// What the ped measures, in metres.
    fn measure(&mut self, ped: Guid) -> Option<f32>;
}

/// Where a person's height is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stand {
    /// To be set.
    Asked,
    /// Set, and what the ped measured then (none: it could not be read).
    Set(Option<f32>),
    /// The game has no such height for this ped.
    Refused,
}

/// The people given a height.
#[derive(Debug, Default)]
pub(crate) struct Heights {
    people: BTreeMap<Guid, (u16, Stand)>,
    frame: u64,
}

impl Heights {
    const fn new() -> Self {
        Self {
            people: BTreeMap::new(),
            frame: 0,
        }
    }

    /// `ped` is to stand `centimetres` tall; 0 forgets it.
    pub(crate) fn give(&mut self, ped: Guid, centimetres: u16) {
        if centimetres == 0 {
            self.people.remove(&ped);
        } else if self.people.get(&ped).map(|(height, _)| *height) != Some(centimetres) {
            self.people.insert(ped, (centimetres, Stand::Asked));
        }
    }

    /// Whether the game has no such height for `ped`.
    pub(crate) fn refused(&self, ped: Guid) -> bool {
        matches!(self.people.get(&ped), Some((_, Stand::Refused)))
    }

    /// One frame: heights asked for are set, and now and then those set are read back. The people
    /// whose height the game refused this frame.
    pub(crate) fn step(&mut self, game: &mut impl Measure) -> Vec<(Guid, u16)> {
        self.frame = self.frame.wrapping_add(1);
        let look = self.frame.is_multiple_of(CHECK_EVERY);
        let mut refused = Vec::new();
        self.people.retain(|&ped, (height, stand)| {
            if !game.live(ped) {
                return false;
            }
            if look
                && let Stand::Set(Some(was)) = *stand
                && game
                    .measure(ped)
                    .is_some_and(|now| (now - was).abs() > SAME_HEIGHT)
            {
                *stand = Stand::Asked;
            }
            if *stand == Stand::Asked && !game.limp(ped) {
                *stand = if game.set(ped, *height) {
                    Stand::Set(game.measure(ped))
                } else {
                    refused.push((ped, *height));
                    Stand::Refused
                };
            }
            true
        });
        refused
    }
}

static HEIGHTS: Mutex<Heights> = Mutex::new(Heights::new());

fn heights() -> std::sync::MutexGuard<'static, Heights> {
    HEIGHTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The game as heights reach it, for one frame.
struct InGame<'a, 'b> {
    game: &'a Game<'b>,
}

impl Measure for InGame<'_, '_> {
    fn live(&mut self, ped: Guid) -> bool {
        self.game.valid(ped)
    }

    fn limp(&mut self, ped: Guid) -> bool {
        self.game.bool(native!("IS_PED_RAGDOLL"), &[entity(ped)])
    }

    fn set(&mut self, ped: Guid, centimetres: u16) -> bool {
        self.game.bool(
            native!("_SET_PED_HEIGHT_IN_CENTIMETRES"),
            &[entity(ped), json!(centimetres)],
        )
    }

    fn measure(&mut self, ped: Guid) -> Option<f32> {
        self.game.float(native!("_GET_PED_HEIGHT"), &[entity(ped)])
    }
}

/// `ped`, one the framework made, is to stand `centimetres` tall (0: as tall as it was made).
pub(crate) fn give(ped: Guid, centimetres: u16) {
    heights().give(ped, centimetres);
}

/// [`give`], done in this frame: whether the game could.
pub(crate) fn give_now(game: &Game, ped: Guid, centimetres: u16) -> bool {
    give(ped, centimetres);
    step(game);
    !heights().refused(ped)
}

/// Everyone forgotten (a seat taken back): the people go with the server's world.
pub(crate) fn clear() {
    heights().people.clear();
}

/// Once a frame, on the main thread.
pub(crate) fn step(game: &Game) {
    let mut heights = heights();
    if heights.people.is_empty() {
        return;
    }
    for (ped, height) in heights.step(&mut InGame { game }) {
        tracing::warn!("look: {ped:032X}: this game has no height of {height} cm for it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PED: Guid = 7;

    /// A game whose peds measure what they were given, in metres.
    #[derive(Default)]
    struct Body {
        gone: bool,
        limp: bool,
        /// The heights it has.
        rows: Vec<u16>,
        metres: f32,
        sets: Vec<u16>,
    }

    impl Measure for Body {
        fn live(&mut self, _: Guid) -> bool {
            !self.gone
        }

        fn limp(&mut self, _: Guid) -> bool {
            self.limp
        }

        fn set(&mut self, _: Guid, centimetres: u16) -> bool {
            self.sets.push(centimetres);
            let has = self.rows.contains(&centimetres);
            if has {
                self.metres = f32::from(centimetres) / 100.0;
            }
            has
        }

        fn measure(&mut self, _: Guid) -> Option<f32> {
            Some(self.metres)
        }
    }

    fn body() -> Body {
        Body {
            rows: romevi_session::LOOK_HEIGHTS.to_vec(),
            metres: 1.82,
            ..Body::default()
        }
    }

    fn frames(heights: &mut Heights, game: &mut Body, count: u64) {
        for _ in 0..count {
            heights.step(game);
        }
    }

    #[test]
    fn a_height_is_set_once_and_again_when_the_game_changed_it() {
        let (mut heights, mut game) = (Heights::default(), body());
        heights.give(PED, 192);
        frames(&mut heights, &mut game, CHECK_EVERY * 3);
        assert_eq!(game.sets, [192]);
        // The same height again asks nothing; the game gave the ped another one.
        heights.give(PED, 192);
        game.metres = 1.82;
        frames(&mut heights, &mut game, CHECK_EVERY);
        assert_eq!(game.sets, [192, 192]);
        heights.give(PED, 167);
        frames(&mut heights, &mut game, 1);
        assert_eq!(game.sets, [192, 192, 167]);
    }

    #[test]
    fn a_limp_body_waits_and_a_ped_that_is_gone_is_forgotten() {
        let (mut heights, mut game) = (Heights::default(), body());
        game.limp = true;
        heights.give(PED, 187);
        frames(&mut heights, &mut game, 5);
        assert!(game.sets.is_empty() && !heights.refused(PED));
        game.limp = false;
        frames(&mut heights, &mut game, 1);
        assert_eq!(game.sets, [187]);
        game.gone = true;
        frames(&mut heights, &mut game, 1);
        assert!(heights.people.is_empty());
        heights.give(PED, 187);
        heights.give(PED, 0);
        assert!(heights.people.is_empty(), "0 forgets");
    }

    #[test]
    fn a_height_the_game_has_not_is_refused_once() {
        let (mut heights, mut game) = (Heights::default(), Body::default());
        heights.give(PED, 187);
        assert_eq!(heights.step(&mut game), [(PED, 187)]);
        assert!(heights.refused(PED));
        assert!(heights.step(&mut game).is_empty());
        assert_eq!(game.sets, [187]);
    }
}
