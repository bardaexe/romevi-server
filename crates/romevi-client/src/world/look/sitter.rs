// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A person in a look, made out of sight for a moment: hidden, frozen, invincible and passed through,
//! dressed, then taken away again (the character switcher's portraits) or put in somebody's place
//! ([`super::successor`]). Only this game has it, and it is never the one a resource previews.
//!
//! The game starts every person in clothes of its own choice, and now and then loses the last of the parts
//! it started with while the look's pieces take their places. Such a person wears everything and is never
//! drawn but for specks or the hair, however long one waits, so another one is made at once.

use std::time::{Duration, Instant};

use romevi_session::Look;

use super::orders::Wanted;
use crate::game::making::{Body, step};
use crate::game::{Game, dress, every_style, height};
use romevi_game::outfit::Source;

/// The people of one look that may lose their parts before the look counts as one that cannot be made: one
/// in ten did.
const MOST_SPOILT: u32 = 6;

/// How long a person who keeps the clothes the game made them in is given to be drawn in them.
const OWN_CLOTHES_LAND: Duration = Duration::from_secs(1);

/// Where a person's making is.
enum Stage {
    Making(Body),
    Dressing(u128),
    /// In the clothes the game made them in, since when: the look has no pieces.
    OwnClothes(u128, Instant),
    Ready(u128),
    Failed,
}

/// The person, from the order to make it until [`Sitter::leave`].
pub(crate) struct Sitter {
    look: Look,
    source: Source,
    stage: Stage,
    /// The present person was seen with its model's parts (a model may have none).
    was_whole: bool,
    /// The people who lost theirs.
    spoilt: u32,
}

impl Sitter {
    /// One to be photographed.
    pub(crate) fn new(look: Look) -> Self {
        Self::dressed_as(look, Source::Portrait)
    }

    pub(super) fn dressed_as(look: Look, source: Source) -> Self {
        let stage = Stage::Making(Body::loading(look.model));
        Self {
            look,
            source,
            stage,
            was_whole: false,
            spoilt: 0,
        }
    }

    pub(crate) fn look(&self) -> &Look {
        &self.look
    }

    /// The person, once dressed.
    pub(crate) fn ready(&self) -> Option<u128> {
        match self.stage {
            Stage::Ready(ped) => Some(ped),
            _ => None,
        }
    }

    /// Whether this game could not make it.
    pub(crate) fn failed(&self) -> bool {
        matches!(self.stage, Stage::Failed)
    }

    /// One frame of its making, at `at`.
    pub(crate) fn step(&mut self, game: &Game, at: [f32; 3], now: Instant) {
        self.stage = match std::mem::replace(&mut self.stage, Stage::Failed) {
            Stage::Making(body) => self.made(game, body, at, now),
            Stage::Dressing(ped) => self.dressed(game, ped, now),
            Stage::OwnClothes(ped, since) => self.in_own_clothes(game, ped, since, now),
            Stage::Ready(ped) if !game.valid(ped) => Stage::Failed,
            stage => stage,
        };
        if let Stage::Dressing(ped) | Stage::Ready(ped) = self.stage {
            match dress::whole(game, ped) {
                Some(false) if self.was_whole => self.make_another(game, ped, now),
                Some(whole) => self.was_whole = whole,
                None => {}
            }
        }
    }

    /// `ped` lost its parts: it goes, and another one is made.
    fn make_another(&mut self, game: &Game, ped: u128, now: Instant) {
        super::leftovers::retire(game, ped, now);
        self.was_whole = false;
        self.spoilt += 1;
        tracing::debug!(
            "look: {ped:032X} lost its model's parts ({} of this look)",
            self.spoilt
        );
        self.stage = if self.spoilt > MOST_SPOILT {
            Stage::Failed
        } else {
            Stage::Making(Body::loading(self.look.model))
        };
    }

    /// The look as the dresser takes it: no order of the server's.
    fn wanted(&self) -> Wanted {
        Wanted {
            token: 0,
            model: self.look.model,
            pieces: self.look.pieces.clone(),
            variants: self.look.variants.clone(),
            height: self.look.height,
        }
    }

    fn made(&self, game: &Game, mut body: Body, at: [f32; 3], now: Instant) -> Stage {
        let model = self.look.model;
        let name = || format!("sitter in model {model:016X}");
        step(game, &mut body, at, 0.0, false, &mut 0, &name);
        if super::own::making_failed(&body, model) {
            super::leftovers::abandon(game, body, now);
            return Stage::Failed;
        }
        let Some(ped) = body.live() else {
            return Stage::Making(body);
        };
        super::preview::still(game, ped);
        if self.look.pieces.is_empty() {
            return Stage::OwnClothes(ped, now);
        }
        super::dress_in(ped, &self.wanted(), self.source);
        Stage::Dressing(ped)
    }

    fn dressed(&self, game: &Game, ped: u128, now: Instant) -> Stage {
        let Some(dressed) = every_style::take(ped) else {
            if !every_style::busy(ped) {
                super::dress_in(ped, &self.wanted(), self.source);
            }
            return Stage::Dressing(ped);
        };
        if !dressed.done || super::own::bare(&self.look.pieces, &dressed.missing) {
            super::leftovers::retire(game, ped, now);
            return Stage::Failed;
        }
        height::give_now(game, ped, self.look.height);
        Stage::Ready(ped)
    }

    fn in_own_clothes(&self, game: &Game, ped: u128, since: Instant, now: Instant) -> Stage {
        if !game.valid(ped) {
            return Stage::Failed;
        }
        if now.saturating_duration_since(since) < OWN_CLOTHES_LAND {
            return Stage::OwnClothes(ped, since);
        }
        height::give_now(game, ped, self.look.height);
        Stage::Ready(ped)
    }

    /// It goes, whatever its making had come to.
    pub(crate) fn leave(self, game: &Game, now: Instant) {
        match self.stage {
            Stage::Making(body) => super::leftovers::abandon(game, body, now),
            Stage::Dressing(ped) | Stage::OwnClothes(ped, _) | Stage::Ready(ped) => {
                super::leftovers::retire(game, ped, now);
            }
            Stage::Failed => {}
        }
    }
}
