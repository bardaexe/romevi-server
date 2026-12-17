// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Dialogs: a question to a player and the choice their game answers.
use std::time::{Duration, Instant};

use romevi_session::gameui as wire;
use romevi_session::packet::ToClient;

use super::registry::{Fired, Refused, Registry};
use super::view::View;

pub(super) struct OpenDialog {
    pub(super) resource: String,
    pub(super) id: u32,
    pub(super) choices: u32,
    pub(super) deadline: Option<Instant>,
}

impl Registry {
    // --- Dialogs --------------------------------------------------------------------------

    /// Ask `player`: the dialog's id. Whatever they had open (a menu, a dialog) is replaced.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ask(
        &mut self,
        view: &dyn View,
        now: Instant,
        resource: &str,
        player: u64,
        title: &str,
        text: &str,
        choices: &[String],
        timeout: Option<Duration>,
    ) -> Result<u32, Refused> {
        self.reachable(view, player)?;
        let choices: Vec<String> = choices
            .iter()
            .take(wire::MAX_CHOICES)
            .map(|choice| wire::clean(choice, wire::MAX_LABEL))
            .collect();
        if choices.is_empty() {
            return Err("empty");
        }
        self.replace(player, "replaced");
        let id = self.next_serial();
        self.player(player).dialog = Some(OpenDialog {
            resource: resource.to_owned(),
            id,
            choices: choices.len() as u32,
            deadline: timeout.map(|timeout| now + timeout),
        });
        self.send(
            player,
            ToClient::UiDialog {
                id,
                title: wire::clean(title, wire::MAX_LABEL),
                text: wire::clean(text, wire::MAX_TEXT),
                choices,
            },
        );
        Ok(id)
    }

    /// The game of `player` answered dialog `id`: whether it counts.
    pub(crate) fn answered(&mut self, player: u64, id: u32, choice: Option<u32>) -> bool {
        let Some(state) = self.players.get_mut(&player) else {
            return false;
        };
        let valid = state.dialog.as_ref().is_some_and(|dialog| {
            dialog.id == id && choice.is_none_or(|c| (1..=dialog.choices).contains(&c))
        });
        if !valid {
            return false;
        }
        state.dialog = None;
        self.fired.push(Fired::Answered {
            id,
            player,
            choice,
            left: false,
        });
        true
    }

    /// Take `player`'s dialog down (its answer is none).
    pub(crate) fn close_dialog(&mut self, player: u64) -> bool {
        let Some(dialog) = self.players.get_mut(&player).and_then(|s| s.dialog.take()) else {
            return false;
        };
        self.send(player, ToClient::UiDialogClose { id: dialog.id });
        self.fired.push(Fired::Answered {
            id: dialog.id,
            player,
            choice: None,
            left: false,
        });
        true
    }
}
