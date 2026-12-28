// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One registry for the server: what each player's game was sent and can show, what is to be
//! sent and what resources are to hear; the players and the resources coming and going.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use romevi_session::gameui::{Support, Target};
use romevi_session::packet::ToClient;

use super::asking::{Answer, AskKey};
use super::dialogs::OpenDialog;
use super::faces::{Face, FaceKey, Whom};
use super::interactions::{Entry, On};
use super::menus::OpenMenu;
use super::pause::Pause;
use super::switcher::{self, Switchers};
use super::view::View;

/// The most packets waiting to go out to games; beyond it the oldest is dropped.
const MAX_WAITING: usize = 8192;

#[derive(Default)]
pub(super) struct PlayerUi {
    /// The prompts this player's game has, by the number it knows them by.
    pub(super) faces: BTreeMap<u32, Face>,
    /// When they last used each (a use that counted).
    pub(super) uses: BTreeMap<FaceKey, Instant>,
    /// What the resources last said of the options near them.
    pub(super) answers: BTreeMap<AskKey, Answer>,
    pub(super) menu: Option<OpenMenu>,
    pub(super) dialog: Option<OpenDialog>,
    pub(super) notices: VecDeque<Instant>,
    /// What their game said it can show; everything until it says.
    pub(super) support: Option<Support>,
}

impl PlayerUi {
    pub(super) fn support(&self) -> Support {
        self.support.unwrap_or(Support::ALL)
    }
}

/// What resources are to hear, as the hooks' ids and arguments.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fired {
    /// An option's `action` and `Interaction.OnUsed(interaction, player, position, ...)`; first
    /// its `canInteract`, when it `asks`.
    Used {
        key: AskKey,
        player: u64,
        at: [f32; 3],
        asks: bool,
    },
    /// `Menu.OnSelected(menu, player, selection)`: `row` from 0.
    Selected { menu: u32, player: u64, row: u32 },
    /// `Menu.OnHighlighted`.
    Highlighted { menu: u32, player: u64, row: u32 },
    /// `Menu.OnClosed(menu, player, reason)`.
    Closed {
        menu: u32,
        player: u64,
        reason: &'static str,
    },
    /// A dialog's answer: its choice (1 the first), none when dismissed, timed out or replaced;
    /// `left` when the player left.
    Answered {
        id: u32,
        player: u64,
        choice: Option<u32>,
        left: bool,
    },
    /// The pause menu's pages.
    Pause(super::pause::Fired),
    /// The character switcher.
    Switcher(switcher::Fired),
}

impl Fired {
    /// The hook's id and its arguments, as `Runtime::fire` takes them.
    pub(crate) fn hook(&self) -> (&'static str, Vec<serde_json::Value>) {
        use serde_json::json;
        match *self {
            Fired::Used {
                key, player, at, ..
            } => ("Interaction.OnUsed", option_args(player, key, Some(at))),
            Fired::Selected { menu, player, row } => (
                "Menu.OnSelected",
                vec![json!(menu), json!(player), json!(row + 1)],
            ),
            Fired::Highlighted { menu, player, row } => (
                "Menu.OnHighlighted",
                vec![json!(menu), json!(player), json!(row + 1)],
            ),
            Fired::Closed {
                menu,
                player,
                reason,
            } => (
                "Menu.OnClosed",
                vec![json!(menu), json!(player), json!(reason)],
            ),
            Fired::Answered {
                id,
                player,
                choice,
                left,
            } => (
                DIALOG_ANSWERED,
                vec![json!(id), json!(player), json!(choice), json!(left)],
            ),
            Fired::Pause(ref fired) => fired.hook(),
            Fired::Switcher(ref fired) => fired.hook(),
        }
    }
}

/// What the hooks about an option are given: the interaction, the player, where, the option's
/// key, and which entity or player of many it is on.
pub(crate) fn option_args(
    player: u64,
    (id, whom, option): AskKey,
    at: Option<[f32; 3]>,
) -> Vec<serde_json::Value> {
    use serde_json::json;
    let (entity, other) = match whom {
        Whom::Own => (None, None),
        Whom::Entity(entity) => (Some(entity), None),
        Whom::Player(other) => (None, Some(other)),
    };
    vec![
        json!(id),
        json!(player),
        json!(at),
        json!(option),
        json!(entity),
        json!(other),
    ]
}

/// The internal hook an option's `canInteract` answers.
pub(crate) const CAN_INTERACT: &str = "romevi:canInteract";
/// The internal hook that runs an option's `action`.
pub(crate) const ACTION: &str = "romevi:interactionAction";

/// The internal hook `Dialog.Ask`'s promises listen on.
pub(crate) const DIALOG_ANSWERED: &str = "romevi:dialogAnswered";

/// Why a call was refused, as the Lua API returns it.
pub(crate) type Refused = &'static str;

/// One registry for the server.
#[derive(Default)]
pub(crate) struct Registry {
    pub(super) next_id: u32,
    pub(super) next_serial: u32,
    pub(super) next_menu: u32,
    pub(super) interactions: BTreeMap<u32, Entry>,
    pub(super) players: BTreeMap<u64, PlayerUi>,
    pub(super) out: Vec<(u64, ToClient)>,
    pub(super) fired: Vec<Fired>,
    /// The options to ask about: when each was last asked, for whom.
    pub(super) due: Vec<(Option<Instant>, u64, AskKey)>,
    /// Uses that did not count since the last [`Registry::take_refused`], for the log.
    pub(super) refused: u64,
    /// The pause menu's entries and pages.
    pub(crate) pause: Pause,
    /// The characters each player may switch to.
    pub(crate) switcher: Switchers,
}

impl Registry {
    pub(super) fn next_id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    /// A new menu's id, unique on the server (hooks are fired to every resource by it).
    pub(crate) fn new_menu_id(&mut self) -> u32 {
        self.next_menu = self.next_menu.wrapping_add(1).max(1);
        self.next_menu
    }

    pub(super) fn next_serial(&mut self) -> u32 {
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        self.next_serial
    }

    pub(super) fn player(&mut self, id: u64) -> &mut PlayerUi {
        self.players.entry(id).or_default()
    }

    pub(super) fn send(&mut self, player: u64, packet: ToClient) {
        // A game that takes nothing does not grow the server's memory.
        if self.out.len() >= MAX_WAITING {
            self.out.remove(0);
        }
        self.out.push((player, packet));
    }

    /// What is to be sent, to whom, oldest first.
    pub(crate) fn take_out(&mut self) -> Vec<(u64, ToClient)> {
        let mut out = std::mem::take(&mut self.out);
        out.extend(self.pause.take_out());
        out.extend(self.switcher.take_out());
        out
    }

    /// What resources are to hear, oldest first.
    pub(crate) fn take_fired(&mut self) -> Vec<Fired> {
        let mut fired = std::mem::take(&mut self.fired);
        fired.extend(self.pause.take_fired().into_iter().map(Fired::Pause));
        let switched = self.switcher.take_fired().into_iter();
        fired.extend(switched.map(Fired::Switcher));
        fired
    }

    /// How many uses did not count since the last call.
    pub(crate) fn take_refused(&mut self) -> u64 {
        std::mem::take(&mut self.refused)
    }

    // --- The games, the resources, the world ----------------------------------------------

    /// What `player`'s game said it can show.
    pub(crate) fn support(&mut self, player: u64, support: Support) {
        self.pause.supports(player, support.pause);
        let state = self.player(player);
        state.support = Some(support);
        if !support.interactions {
            // Taken away in the game at the next maintain; nothing more is sent.
            state.faces.clear();
        }
    }

    /// `player`'s game reconnected: it has nothing of what was sent; their menu and dialog end
    /// as if they left, and their interactions are sent again.
    pub(crate) fn reconnected(&mut self, player: u64) {
        self.end_player(player);
        self.pause.reconnected(player);
        self.switcher.reconnected(player);
        self.players.remove(&player);
    }

    /// `player` left.
    pub(crate) fn left(&mut self, player: u64) {
        self.end_player(player);
        self.pause.left(player);
        self.switcher.left(player);
        self.players.remove(&player);
        for entry in self.interactions.values_mut() {
            entry.overrides.remove(&player);
            entry.labels.remove(&player);
            entry.inside.remove(&player);
        }
    }

    pub(super) fn end_player(&mut self, player: u64) {
        let Some(state) = self.players.get_mut(&player) else {
            return;
        };
        if let Some(open) = state.menu.take() {
            self.fired.push(Fired::Closed {
                menu: open.menu,
                player,
                reason: "left",
            });
        }
        if let Some(dialog) = state.dialog.take() {
            self.fired.push(Fired::Answered {
                id: dialog.id,
                player,
                choice: None,
                left: true,
            });
        }
    }

    /// Resource `name` stopped: its interactions, menus and dialogs go (it hears nothing).
    pub(crate) fn stopped(&mut self, name: &str) {
        self.pause.stopped(name);
        self.switcher.stopped(name);
        let gone: Vec<u32> = self
            .interactions
            .iter()
            .filter(|(_, entry)| entry.resource == name)
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.interactions.remove(&id);
        }
        let mut closes = Vec::new();
        for (player, state) in &mut self.players {
            if state
                .menu
                .as_ref()
                .is_some_and(|open| open.resource == name)
                && let Some(open) = state.menu.take()
            {
                closes.push((
                    *player,
                    ToClient::UiMenuClose {
                        serial: open.serial,
                    },
                ));
            }
            if state.dialog.as_ref().is_some_and(|d| d.resource == name)
                && let Some(dialog) = state.dialog.take()
            {
                closes.push((*player, ToClient::UiDialogClose { id: dialog.id }));
            }
        }
        for (player, packet) in closes {
            self.send(player, packet);
        }
    }

    /// Everything that changes with the world: interactions whose entity or player went are
    /// deleted; menus close when their player died, went too far or their anchor went; dialogs
    /// time out; and each game is sent the interactions near its player.
    pub(crate) fn maintain(&mut self, view: &dyn View, now: Instant) {
        let connected: BTreeSet<u64> = view.players().into_iter().collect();
        let gone_players: Vec<u64> = self
            .players
            .keys()
            .filter(|id| !connected.contains(id))
            .copied()
            .collect();
        for player in gone_players {
            self.left(player);
        }
        // Interactions on something that is gone go with it.
        let lost: Vec<u32> = self
            .interactions
            .iter()
            .filter(|(_, entry)| match entry.spec.on {
                On::One(Target::Entity { id, .. }) => view.entity(id).is_none(),
                On::One(Target::Player { id, .. }) => view.player(id).is_none(),
                _ => false,
            })
            .map(|(id, _)| *id)
            .collect();
        for id in lost {
            self.interactions.remove(&id);
        }
        self.pause.maintain(&connected, now);
        self.switcher.maintain(view, &connected);
        self.due.clear();
        let scene = self.scene(view);
        for player in connected {
            let Some(seen) = view.player(player) else {
                continue;
            };
            self.maintain_menu(view, now, player, &seen);
            self.maintain_list(view, player, &seen);
            self.stream(view, &scene, now, (player, &seen));
        }
    }
}
