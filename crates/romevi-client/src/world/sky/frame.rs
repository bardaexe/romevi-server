// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The way's frame: what the server wished, the way's own steps ([`super::rule`]), then what its
//! resources hold ([`super::taken`]), and what the server is told of it.

use std::time::Instant;

use crate::game::Game;
use crate::game::natives::script_camera;
use crate::platform::sky as mail;

use super::live::{act, facts};
use super::rule::{Act, Facts};
use super::{Sky, sky};

/// Once a frame, inside the framework's script thread, whatever else runs.
pub(crate) fn tick(game: &Game) {
    mail::camera_known(romevi_game::camera::ready_known(game.image()));
    let now = Instant::now();
    let mut guard = sky();
    let sky = &mut *guard;
    sky.hear(game, now);
    if !sky.rule.runs() && sky.taken.is_idle() {
        let told = sky.taken.told(&sky.rule, &Facts::default(), now);
        return mail::is_now(told);
    }
    if script_camera::shown() && (sky.rule.is_open() || sky.taken.held.runs()) {
        sky.give_way(game);
    }
    let mut facts = facts(game);
    if sky.rule.runs() {
        if sky.taken.ends_the_screen() {
            let acts = sky.rule.uncover(now);
            sky.carry_out(game, acts);
        }
        let acts = sky.rule.step(&facts, now);
        sky.carry_out(game, acts);
    }
    let automatic = sky.rule.wants_the_screen();
    sky.taken.screen(game, automatic, &facts, now);
    let standing = (sky.placed, sky.travels);
    if sky.taken.camera(game, standing, now) && facts.camera {
        // The way's own camera has done its part: the resource's has the picture.
        act(game, Act::Cut, None);
        facts.camera = false;
    }
    let told = sky.taken.told(&sky.rule, &facts, now);
    mail::is_now(told);
}

/// Whether what hides the world is the game's own loading screen, not the plain cover in its place.
pub(crate) fn shows_the_loading_screen(game: &Game) -> bool {
    let sky = sky();
    let facts = facts(game);
    sky.rule.covers(&facts) && facts.loading
}

impl Sky {
    /// What the server wished since the last frame.
    fn hear(&mut self, game: &Game, now: Instant) {
        let mail::Taken { ended, wish } = mail::take();
        if ended {
            let covered = self.rule.wants_the_screen();
            self.taken.give_back(game, covered);
            (self.placed, self.travels) = (false, false);
        }
        if let Some(wish) = wish {
            self.taken.hear(wish, now);
        }
    }

    pub(super) fn carry_out(&self, game: &Game, acts: Vec<Act>) {
        for what in acts {
            tracing::info!("sky: {what:?}");
            self.act(game, what);
        }
    }

    /// Do `what` for the way; the loading screen stays while a resource keeps it up.
    pub(super) fn act(&self, game: &Game, what: Act) {
        if what != Act::Lower || !self.taken.keeps_the_screen() {
            act(game, what, self.to);
        }
    }

    pub(super) fn give_way(&mut self, game: &Game) {
        if self.rule.is_open() {
            tracing::info!("sky: the camera gives way to the server's");
            let acts = self.rule.cut();
            self.carry_out(game, acts);
        }
        if script_camera::shown() {
            self.taken.give_way(game);
        }
    }
}
