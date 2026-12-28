// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A person in a look, made out of sight for a moment (the character switcher's portraits):
//! hidden, frozen, invincible and passed through, dressed, then taken away again. Only this game
//! has it, and it is never the one a resource previews.

use std::time::Instant;

use romevi_session::Look;

use super::orders::Wanted;
use crate::game::making::{Body, step};
use crate::game::{Game, every_style, height};
use romevi_game::outfit::Source;

/// Where a person's making is.
enum Stage {
    Making(Body),
    Dressing(u128),
    Ready(u128),
    Failed,
}

/// The person, from the order to make it until [`Sitter::leave`].
pub(crate) struct Sitter {
    look: Look,
    stage: Stage,
}

impl Sitter {
    pub(crate) fn new(look: Look) -> Self {
        let stage = Stage::Making(Body::loading(look.model));
        Self { look, stage }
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
            Stage::Ready(ped) if !game.valid(ped) => Stage::Failed,
            stage => stage,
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
        super::dress_in(ped, &self.wanted(), Source::Preview);
        Stage::Dressing(ped)
    }

    fn dressed(&self, game: &Game, ped: u128, now: Instant) -> Stage {
        let Some(dressed) = every_style::take(ped) else {
            if !every_style::busy(ped) {
                super::dress_in(ped, &self.wanted(), Source::Preview);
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

    /// It goes, whatever its making had come to.
    pub(crate) fn leave(self, game: &Game, now: Instant) {
        match self.stage {
            Stage::Making(body) => super::leftovers::abandon(game, body, now),
            Stage::Dressing(ped) | Stage::Ready(ped) => super::leftovers::retire(game, ped, now),
            Stage::Failed => {}
        }
    }
}
