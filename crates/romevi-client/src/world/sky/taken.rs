// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server's resources hold of the way over the sky, carried out in the game: the loading screen
//! ([`Kept`]) and the camera ([`Held`]), each by the server's last wish.

use std::time::Instant;

use romevi_session::sky::{Camera, Over, Stage, Told, Wish};

use crate::game::Game;
use crate::game::natives::script_camera;
use crate::platform::join::{self, Cover};

use super::flight::View;
use super::held::{Held, Show};
use super::kept::Kept;
use super::lens::{self, Lens};
use super::live;
use super::rule::{Act, Facts, Rule};

/// How long the camera takes down to a player whose spawn brings it, in milliseconds.
const DOWN_MS: u32 = 3000;

pub(super) struct Taken {
    wish: Wish,
    /// Where the camera is wished up to, until it may go there.
    pending: Option<Over>,
    /// A camera may have the picture: the player's own story is over.
    pub(super) allowed: bool,
    pub(super) held: Held,
    lens: Lens,
    kept: Kept,
    /// The loading screen hid the world in the last frame.
    screen: bool,
}

impl Taken {
    pub(super) const fn new() -> Self {
        Self {
            wish: Wish {
                serial: 0,
                screen: None,
                text: None,
                camera: Camera::Auto,
            },
            pending: None,
            allowed: false,
            held: Held::new(),
            lens: Lens::new(),
            kept: Kept::new(),
            screen: false,
        }
    }

    /// Nothing is held, wished for or on its way back.
    pub(super) fn is_idle(&self) -> bool {
        let wished = self.wish.screen == Some(true) || self.pending.is_some();
        !wished && !self.held.runs() && self.kept.is_idle()
    }

    /// A resource wished the camera somewhere, or has it.
    pub(super) fn has_the_camera(&self) -> bool {
        self.wish.camera != Camera::Auto || self.pending.is_some() || self.held.runs()
    }

    /// The server's new wish. The parts it leaves as they were go on.
    pub(super) fn hear(&mut self, wish: Wish, now: Instant) {
        if wish.camera != self.wish.camera {
            self.pending = None;
            match wish.camera {
                Camera::Up(over) => self.pending = Some(over),
                Camera::Down { at, ms } => self.held.land(at, ms, now),
                Camera::Auto => {}
            }
        }
        self.wish = wish;
    }

    pub(super) fn ends_the_screen(&self) -> bool {
        self.wish.screen == Some(false)
    }

    pub(super) fn keeps_the_screen(&self) -> bool {
        self.wish.screen == Some(true) || self.kept.holds()
    }

    /// One frame of the loading screen; `automatic`: the way has it up for itself.
    pub(super) fn screen(&mut self, game: &Game, automatic: bool, facts: &Facts, now: Instant) {
        // The one the game starts with is up: it goes over to ours once that ends.
        let wanted = self.wish.screen == Some(true) && !join::loading();
        let Some(what) = self.kept.step((wanted, automatic), facts, now) else {
            return;
        };
        tracing::info!("sky: for a resource: {what:?}");
        match what {
            Act::Raise => {
                join::set_kept(true);
                if !automatic {
                    join::set_cover(Cover::Line);
                }
                live::act(game, what, None);
            }
            Act::Show => join::set_kept(false),
            _ => live::act(game, what, None),
        }
    }

    /// One frame of the camera; the player stands where the server put them (`placed`), or is on the way
    /// there (`travels`). Whether it has the picture.
    pub(super) fn camera(
        &mut self,
        game: &Game,
        (placed, travels): (bool, bool),
        now: Instant,
    ) -> bool {
        if !self.held.runs() && self.pending.is_none() {
            return false;
        }
        let stands = lens::stands(game, travels);
        if self.allowed
            && let Some(at) = stands.at
            && let Some(over) = self.pending.take()
        {
            tracing::info!("sky: a resource takes the camera up");
            script_camera::forget();
            let sees = lens::sees(game).unwrap_or_else(|| View::over(at, &over));
            self.held.go(over, sees, at, now);
        }
        if self.held.is_up() && self.wish.camera == Camera::Auto && placed && !travels {
            self.held.land(None, DOWN_MS, now);
        }
        match self.held.step(&stands, now) {
            Some(Show::View(view, focus)) => {
                // A trip loads the world around its own end.
                let focus = (!travels).then_some(focus);
                if !self.lens.show(game, view, focus) {
                    tracing::warn!("sky: the game makes no camera; the resource's is let go");
                    self.give_way(game);
                }
            }
            Some(Show::Ease) => self.lens.ease(game),
            Some(Show::End) => {
                tracing::info!("sky: the resource's camera is down");
                self.lens.end(game, false);
            }
            None => {}
        }
        self.lens.is_shown()
    }

    /// Where both are, as the server is told.
    pub(super) fn told(&mut self, rule: &Rule, facts: &Facts, now: Instant) -> Told {
        let hides = join::loading() || rule.covers(facts) || self.kept.is_up();
        // On its way from the one the game or the join had up to a resource's: up all along.
        self.screen = hides || self.screen && self.keeps_the_screen();
        let camera = if self.held.runs() {
            self.held.stage(now)
        } else if self.pending.is_some() {
            Stage::Rising
        } else {
            rule.told(facts)
        };
        Told {
            serial: self.wish.serial,
            screen: self.screen,
            camera,
        }
    }

    /// A resource's own camera has the picture, or there is none to be had: ours goes.
    pub(super) fn give_way(&mut self, game: &Game) {
        if self.held.runs() {
            self.held = Held::new();
            self.lens.end(game, script_camera::shown());
        }
    }

    /// Everything goes back at once: the session ended, or the next way over the sky begins. `automatic`:
    /// the way has the loading screen up for itself.
    pub(super) fn give_back(&mut self, game: &Game, automatic: bool) {
        if self.held.runs() {
            self.lens.end(game, false);
        }
        if self.kept.holds() && !automatic {
            live::let_the_screen_go(game);
        }
        join::set_kept(false);
        *self = Self::new();
    }
}
