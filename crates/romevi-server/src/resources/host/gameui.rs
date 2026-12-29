// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own interactions, menus, dialogs and notices: the registry refreshed with the
//! players, and what it says sent to their games.

use super::Host;
use crate::resources::api::player;
use crate::world::gameui::{ACTION, ASK_TIME, AskKey, CAN_INTERACT, Fired, Question, option_args};
use std::time::Instant;

/// The kind of the server's own notices (`romevi_session::gameui::NOTICE_KINDS`).
const SERVER_NOTICE: &str = "card";

impl Host {
    /// A game's UI report, checked by the registry against the world as it is now.
    /// The players as the UI registry sees them, read again: where they are, alive, spawned,
    /// their bucket.
    pub(in crate::resources) fn ui_refresh(&mut self) {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = crate::resources::gameui::lock(&self.ui);
        let book = &self.book;
        crate::resources::gameui::refresh(
            &mut state,
            &self.players,
            |id| player::is_spawned(book, id),
            shared.as_deref(),
        );
    }

    /// A notice of the server's own for `player`, or for everyone in the world. A game that cannot
    /// show one is left out.
    pub(in crate::resources) fn tell(&mut self, player: Option<u64>, title: &str, text: &str) {
        let everyone: Vec<u64> = self.players.keys().copied().collect();
        let told = player.map_or(everyone, |player| vec![player]);
        self.ui_report(|registry, live, now| {
            for player in told {
                let _ = registry.notify(live, now, player, SERVER_NOTICE, title, text, None);
            }
        });
    }

    pub(super) fn ui_report(
        &mut self,
        report: impl FnOnce(
            &mut crate::world::gameui::Registry,
            &crate::resources::gameui::Live,
            Instant,
        ),
    ) {
        self.ui_refresh();
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let mut state = crate::resources::gameui::lock(&self.ui);
        let crate::resources::gameui::UiState { registry, players } = &mut *state;
        let live = crate::resources::gameui::Live {
            players,
            world: shared,
        };
        report(registry, &live, Instant::now());
    }

    /// What the UI registry wants sent, sent; what resources should hear, fired.
    pub(super) fn ui_outgoing(&mut self) {
        let (out, fired) = {
            let mut state = crate::resources::gameui::lock(&self.ui);
            (state.registry.take_out(), state.registry.take_fired())
        };
        for (player, packet) in out {
            if let Ok(target) = i64::try_from(player) {
                self.send(target, &packet);
            }
        }
        for fired in fired {
            if let Fired::Used {
                key,
                player,
                at,
                asks,
            } = fired
                && !self.ui_use_option(key, player, at, asks)
            {
                continue;
            }
            let (hook, args) = fired.hook();
            self.runtime.fire(hook, &args);
        }
    }

    /// `player` uses an option: its resource is asked once more, then its `action` runs. False
    /// when the resource says no: nobody hears of the use then.
    fn ui_use_option(&mut self, key: AskKey, player: u64, at: [f32; 3], asks: bool) -> bool {
        let question =
            crate::resources::gameui::lock(&self.ui)
                .registry
                .question(player, key, Some(at));
        // Its interaction or option went since.
        let Some(question) = question else {
            return false;
        };
        if asks && !self.ui_ask(&question, Instant::now()) {
            return false;
        }
        self.runtime.fire_in(
            &question.resource,
            (ACTION, &option_name(&question)),
            &option_args(player, key, Some(at)),
        );
        true
    }

    /// Ask a resource whether an option is for a player: yes only when its function returned
    /// true. One that fails is told to the log once.
    fn ui_ask(&mut self, question: &Question, now: Instant) -> bool {
        let args = option_args(question.player, question.key, question.place);
        let what = format!("{}, canInteract", option_name(question));
        let said = self.runtime.question(
            &question.resource,
            (CAN_INTERACT, &what),
            &args,
            question.told,
        );
        let mut state = crate::resources::gameui::lock(&self.ui);
        let registry = &mut state.registry;
        registry.answer(question.player, question.key, said, now);
        said == Some(true)
    }

    /// Ask what is due, as long as [`ASK_TIME`] allows: the rest is due again at the next step.
    fn ui_ask_due(&mut self, now: Instant) {
        let questions = crate::resources::gameui::lock(&self.ui)
            .registry
            .take_questions();
        let began = Instant::now();
        for question in questions {
            self.ui_ask(&question, now);
            if began.elapsed() >= ASK_TIME {
                break;
            }
        }
    }

    /// The UI registry's maintain step (`crate::world::gameui::Registry::maintain`), at most every
    /// [`crate::world::gameui::MAINTAIN_EVERY`]: the players as it sees them are read again first.
    pub fn ui_maintain(&mut self, now: Instant) {
        if self.ui_maintained.is_some_and(|at| {
            now.saturating_duration_since(at) < crate::world::gameui::MAINTAIN_EVERY
        }) {
            return;
        }
        self.ui_maintained = Some(now);
        self.ui_refresh();
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade);
        let (refused, dropped) = {
            let mut state = crate::resources::gameui::lock(&self.ui);
            let crate::resources::gameui::UiState { registry, players } = &mut *state;
            let live = crate::resources::gameui::Live {
                players,
                world: shared,
            };
            registry.maintain(&live, now);
            (registry.take_refused(), registry.pause.take_dropped(now))
        };
        self.ui_ask_due(now);
        if dropped > 0 {
            debug!(
                "resource",
                "pause_reports_dropped: {dropped} report(s) of pause menu pages came faster than a player presses and did not count"
            );
        }
        if refused > 0 {
            debug!(
                "resource",
                "interaction_refused: {refused} use(s) of interactions did not count (too far, too soon, not shown to the player, or gone)"
            );
        }
    }
}

/// An option as the log names it.
fn option_name(question: &Question) -> String {
    format!("interaction {}, option '{}'", question.key.0, question.name)
}
