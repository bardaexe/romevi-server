// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Menus: opened by resources, the rows the games choose and highlight, closed by either.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use romevi_session::gameui::{self as wire, Closed, Row, Support};
use romevi_session::packet::ToClient;

use super::faces::Whom;
use super::registry::{Fired, PlayerUi, Refused, Registry};
use super::view::{PlayerView, View, distance};
use super::{HIGHLIGHTS_PER_SECOND, MENU_REACH};

/// Where a menu hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    Position([f32; 3]),
    Entity(u32),
    Player(u64),
    Interaction(u32),
}

pub(super) struct OpenMenu {
    pub(super) resource: String,
    pub(super) menu: u32,
    pub(super) serial: u32,
    pub(super) disabled: Vec<bool>,
    pub(super) at: Option<Anchor>,
    pub(super) highlights: VecDeque<Instant>,
    /// For the options of an interaction: which.
    pub(super) listed: Option<Listed>,
}

/// The options of an interaction in the list menu.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Listed {
    pub(super) interaction: u32,
    pub(super) whom: Whom,
    pub(super) at: [f32; 3],
    /// The option of each row.
    pub(super) options: Vec<u32>,
    /// Of the interaction when the rows were sent.
    pub(super) version: u64,
}

impl OpenMenu {
    pub(super) fn new(resource: String, menu: u32, serial: u32, rows: &[Row]) -> Self {
        Self {
            resource,
            menu,
            serial,
            disabled: rows.iter().map(|row| row.disabled).collect(),
            at: None,
            highlights: VecDeque::new(),
            listed: None,
        }
    }
}

impl Registry {
    // --- Menus ----------------------------------------------------------------------------

    pub(super) fn anchor_position(&self, view: &dyn View, at: Anchor) -> Option<[f32; 3]> {
        match at {
            Anchor::Position(position) => Some(position),
            Anchor::Entity(id) => view.entity(id).map(|e| e.position),
            Anchor::Player(id) => view.player(id).and_then(|p| p.position),
            Anchor::Interaction(id) => self.position_of(view, id),
        }
    }

    /// Whether `player` can be shown a menu or a dialog now.
    pub(super) fn reachable(&self, view: &dyn View, player: u64) -> Result<PlayerView, Refused> {
        let seen = view.player(player).ok_or("gone")?;
        if !seen.spawned {
            return Err("not-spawned");
        }
        if !seen.alive {
            return Err("dead");
        }
        if !self
            .players
            .get(&player)
            .map_or(Support::ALL, PlayerUi::support)
            .menu
        {
            return Err("unsupported");
        }
        Ok(seen)
    }

    /// Open menu `menu` of `resource` for `player`, with these rows: the opening's serial.
    /// Whatever they had open (a menu, a dialog) is replaced.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_menu(
        &mut self,
        view: &dyn View,
        resource: &str,
        player: u64,
        menu: u32,
        title: &str,
        rows: Vec<Row>,
        highlight: u32,
        at: Option<Anchor>,
    ) -> Result<u32, Refused> {
        let seen = self.reachable(view, player)?;
        let at_position = match at {
            Some(anchor) => Some(self.anchor_position(view, anchor).ok_or("gone")?),
            None => None,
        };
        if let (Some(at), Some(position)) = (at_position, seen.position)
            && distance(at, position) > MENU_REACH
        {
            return Err("too-far");
        }
        let rows = clean_rows(rows);
        if rows.is_empty() {
            return Err("empty");
        }
        self.replace(player, "replaced");
        let serial = self.next_serial();
        let highlight = highlight.min(rows.len() as u32 - 1);
        let open = OpenMenu {
            at,
            ..OpenMenu::new(resource.to_owned(), menu, serial, &rows)
        };
        self.show_menu(player, open, title, (rows, highlight, at_position));
        Ok(serial)
    }

    /// `open` is what `player` has open now, and their game is sent it.
    pub(super) fn show_menu(
        &mut self,
        player: u64,
        open: OpenMenu,
        title: &str,
        (rows, highlight, at): (Vec<Row>, u32, Option<[f32; 3]>),
    ) {
        let serial = open.serial;
        self.player(player).menu = Some(open);
        self.send(
            player,
            ToClient::UiMenu(wire::Menu {
                serial,
                title: wire::clean(title, wire::MAX_LABEL),
                rows,
                highlight,
                at,
            }),
        );
    }

    /// Close what `player` has open in the game's list menu (a menu, a dialog), as `reason`.
    pub(super) fn replace(&mut self, player: u64, reason: &'static str) {
        let Some(state) = self.players.get_mut(&player) else {
            return;
        };
        if let Some(open) = state.menu.take() {
            self.fired.push(Fired::Closed {
                menu: open.menu,
                player,
                reason,
            });
        }
        if let Some(dialog) = state.dialog.take() {
            self.fired.push(Fired::Answered {
                id: dialog.id,
                player,
                choice: None,
                left: false,
            });
        }
    }

    /// New rows for menu `menu` where `player` has it open: a new serial.
    pub(crate) fn menu_rows(&mut self, player: u64, menu: u32, rows: Vec<Row>) -> bool {
        let rows = clean_rows(rows);
        if rows.is_empty() {
            return false;
        }
        let serial = self.next_serial();
        let Some(open) = self
            .players
            .get_mut(&player)
            .and_then(|state| state.menu.as_mut())
            .filter(|open| open.menu == menu)
        else {
            return false;
        };
        let before = open.serial;
        open.serial = serial;
        open.disabled = rows.iter().map(|row| row.disabled).collect();
        self.send(
            player,
            ToClient::UiMenuRows {
                serial,
                before,
                rows,
            },
        );
        true
    }

    /// Close menu `menu` for `player` (every player who has it, when none), as `reason`.
    pub(crate) fn close_menu(
        &mut self,
        player: Option<u64>,
        menu: u32,
        reason: &'static str,
    ) -> bool {
        let players: Vec<u64> = match player {
            Some(player) => vec![player],
            None => self.menu_players(menu),
        };
        let mut closed = false;
        for player in players {
            let Some(state) = self.players.get_mut(&player) else {
                continue;
            };
            if state.menu.as_ref().is_none_or(|open| open.menu != menu) {
                continue;
            }
            let Some(open) = state.menu.take() else {
                continue;
            };
            self.send(
                player,
                ToClient::UiMenuClose {
                    serial: open.serial,
                },
            );
            self.fired.push(Fired::Closed {
                menu,
                player,
                reason,
            });
            closed = true;
        }
        closed
    }

    /// The menu `player` has open, and its resource.
    pub(crate) fn menu_of(&self, player: u64) -> Option<(&str, u32)> {
        let open = self.players.get(&player)?.menu.as_ref()?;
        Some((open.resource.as_str(), open.menu))
    }

    /// Who has menu `menu` open.
    pub(crate) fn menu_players(&self, menu: u32) -> Vec<u64> {
        self.players
            .iter()
            .filter(|(_, state)| state.menu.as_ref().is_some_and(|open| open.menu == menu))
            .map(|(id, _)| *id)
            .collect()
    }

    pub(super) fn current(&mut self, player: u64, serial: u32) -> Option<&mut OpenMenu> {
        self.players
            .get_mut(&player)?
            .menu
            .as_mut()
            .filter(|open| open.serial == serial)
    }

    /// The game of `player` chose row `row` of opening `serial`: whether it counts.
    pub(crate) fn selected(&mut self, player: u64, serial: u32, row: u32) -> bool {
        let Some(open) = self.current(player, serial) else {
            return false;
        };
        if open
            .disabled
            .get(row as usize)
            .is_none_or(|disabled| *disabled)
        {
            return false;
        }
        let menu = open.menu;
        if let Some(listed) = self.listed(player, serial) {
            return self.chose(player, &listed, row);
        }
        self.fired.push(Fired::Selected { menu, player, row });
        true
    }

    /// The game of `player` highlighted row `row` of opening `serial`: whether it counts (at
    /// most [`HIGHLIGHTS_PER_SECOND`]).
    pub(crate) fn highlighted(&mut self, now: Instant, player: u64, serial: u32, row: u32) -> bool {
        let Some(open) = self.current(player, serial) else {
            return false;
        };
        if row as usize >= open.disabled.len() {
            return false;
        }
        while open
            .highlights
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1))
        {
            open.highlights.pop_front();
        }
        if open.highlights.len() >= HIGHLIGHTS_PER_SECOND {
            return false;
        }
        open.highlights.push_back(now);
        let menu = open.menu;
        self.fired.push(Fired::Highlighted { menu, player, row });
        true
    }

    /// The game of `player` closed the menu of opening `serial` by itself.
    pub(crate) fn game_closed(&mut self, player: u64, serial: u32, reason: Closed) -> bool {
        if self.current(player, serial).is_none() {
            return false;
        }
        let Some(open) = self.players.get_mut(&player).and_then(|s| s.menu.take()) else {
            return false;
        };
        self.fired.push(Fired::Closed {
            menu: open.menu,
            player,
            reason: reason.word(),
        });
        true
    }

    pub(super) fn maintain_menu(
        &mut self,
        view: &dyn View,
        now: Instant,
        player: u64,
        seen: &PlayerView,
    ) {
        let anchor = self
            .players
            .get(&player)
            .and_then(|state| state.menu.as_ref())
            .map(|open| open.at);
        if let Some(at) = anchor {
            let reason = if !seen.alive {
                Some("died")
            } else if let Some(at) = at {
                match (self.anchor_position(view, at), seen.position) {
                    (None, _) => Some("too-far"),
                    (Some(at), Some(position)) if distance(at, position) > MENU_REACH => {
                        Some("too-far")
                    }
                    _ => None,
                }
            } else {
                None
            };
            if let Some(reason) = reason
                && let Some((_, menu)) = self.menu_of(player)
            {
                self.close_menu(Some(player), menu, reason);
            }
        }
        let expired = self
            .players
            .get(&player)
            .and_then(|state| state.dialog.as_ref())
            .is_some_and(|dialog| {
                !seen.alive || dialog.deadline.is_some_and(|deadline| now >= deadline)
            });
        if expired {
            self.close_dialog(player);
        }
    }
}

/// Rows with their words cleaned, at most [`wire::MAX_ROWS`].
pub(super) fn clean_rows(rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter()
        .take(wire::MAX_ROWS)
        .map(|row| Row {
            label: wire::clean(&row.label, wire::MAX_ROW),
            description: wire::clean(&row.description, wire::MAX_ROW),
            price: wire::clean(&row.price, wire::MAX_LABEL),
            category: wire::clean(&row.category, wire::MAX_LABEL),
            disabled: row.disabled,
        })
        .collect()
}
