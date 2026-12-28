// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A use of an interaction: whether a press a game reports counts, of the options it shows itself
//! too, and the list of options a press opens in a game that cannot show them, with the choice
//! from it.
use std::time::{Duration, Instant};

use romevi_session::gameui::{Closed, Row, Target};

use super::asking::AskKey;
use super::faces::{Press, Whom, place_of};
use super::interactions::{Entry, FIRST, On};
use super::menus::{Listed, OpenMenu};
use super::registry::{Fired, Registry};
use super::view::{PlayerView, View, distance};
use super::{MIN_USE_GAP, USE_SLACK};

/// The menu number of an interaction's list: no resource's menu has it.
const LIST: u32 = 0;

/// How long a use is remembered: longer than any time between two.
const REMEMBERED: Duration = Duration::from_secs(15);

/// A press that counts so far: on what, where, and what it does.
struct Pressed {
    interaction: u32,
    whom: Whom,
    press: Press,
    at: [f32; 3],
    options: Vec<u32>,
}

impl Registry {
    /// [`Registry::used_option`] of a face's one prompt.
    #[cfg(test)]
    pub(crate) fn used(
        &mut self,
        view: &dyn View,
        now: Instant,
        player: u64,
        (id, claimed): (u32, Option<[f32; 3]>),
    ) -> bool {
        self.used_option(view, now, player, (id, None, claimed))
    }

    /// The game of `player` used face `id`, or `option` of those it shows for it: whether it
    /// counts (and `OnUsed` is raised, or the options are listed). `claimed`: where the object of a model is, as that game says; the
    /// server does not know the map's objects, so it checks only that the player is there.
    pub(crate) fn used_option(
        &mut self,
        view: &dyn View,
        now: Instant,
        player: u64,
        (id, option, claimed): (u32, Option<u32>, Option<[f32; 3]>),
    ) -> bool {
        let Some(pressed) = self.pressed(view, now, player, (id, option, claimed)) else {
            self.refused += 1;
            return false;
        };
        let uses = &mut self.player(player).uses;
        uses.retain(|_, last| now.saturating_duration_since(*last) < REMEMBERED);
        uses.insert((pressed.interaction, pressed.whom, pressed.press), now);
        match pressed.press {
            Press::Uses(option) => {
                let key = (pressed.interaction, pressed.whom, option);
                self.fire_used(player, key, pressed.at);
            }
            Press::Lists => self.list(player, pressed),
        }
        true
    }

    fn pressed(
        &self,
        view: &dyn View,
        now: Instant,
        player: u64,
        (id, option, claimed): (u32, Option<u32>, Option<[f32; 3]>),
    ) -> Option<Pressed> {
        let seen = view.player(player)?;
        let state = self.players.get(&player);
        let face = state.and_then(|state| state.faces.get(&id));
        let (interaction, whom, press) = match (face, option) {
            // Only an option its game was sent.
            (Some(face), Some(key)) => face.options.contains(&key).then_some((
                face.interaction,
                face.whom,
                Press::Uses(key),
            ))?,
            (Some(face), None) => (face.interaction, face.whom, face.press),
            (None, option) => (option.is_none() && self.exists(id, None)).then_some((
                id,
                Whom::Own,
                Press::Uses(FIRST),
            ))?,
        };
        let entry = self.interactions.get(&interaction)?;
        let at = self.place(view, (entry, whom), (player, &seen), claimed)?;
        let far = distance(seen.position?, at);
        let mut options = self.usable((interaction, entry, whom), (player, &seen), far);
        let mut gap = MIN_USE_GAP;
        if let Press::Uses(key) = press {
            let choice = entry.spec.option(key).filter(|option| option.enabled)?;
            options.retain(|option| *option == key);
            gap = gap.max(Duration::from_millis(u64::from(choice.hold)));
        }
        let last = state.and_then(|state| state.uses.get(&(interaction, whom, press)));
        if options.is_empty() || last.is_some_and(|last| now.saturating_duration_since(*last) < gap)
        {
            return None;
        }
        Some(Pressed {
            interaction,
            whom,
            press,
            at,
            options,
        })
    }

    /// Where a face of `entry` is for `player`, when they are in its bucket (its area).
    fn place(
        &self,
        view: &dyn View,
        (entry, whom): (&Entry, Whom),
        (player, seen): (u64, &PlayerView),
        claimed: Option<[f32; 3]>,
    ) -> Option<[f32; 3]> {
        if !entry.open_to(player, seen) {
            return None;
        }
        let bucket = match (&entry.spec.on, whom) {
            // Wherever they are in it.
            (On::Area { .. }, _) => {
                return entry
                    .inside
                    .contains(&player)
                    .then_some(seen.position)
                    .flatten();
            }
            (On::One(Target::Model { .. }), Whom::Own) => {
                return claimed.filter(|at| at.iter().all(|v| v.is_finite()));
            }
            (On::One(Target::Entity { id, .. }), _) => view.entity(*id)?.bucket,
            (_, Whom::Entity(id)) => view.entity(id)?.bucket,
            (On::One(Target::Player { id, .. }), _) if *id == player => return None,
            (On::One(Target::Player { id, .. }), _) => view.player(*id)?.bucket,
            (_, Whom::Player(id)) => view.player(id)?.bucket,
            _ => seen.bucket,
        };
        (bucket == seen.bucket).then(|| place_of(view, &entry.spec.on, whom))?
    }

    /// The options `player`, `far` from it, is shown now, the greyed ones too: a little past their radius, since the
    /// server's place for a player lags their game's.
    fn usable(
        &self,
        (id, entry, whom): (u32, &Entry, Whom),
        (player, seen): (u64, &PlayerView),
        far: f32,
    ) -> Vec<u32> {
        let mut open = self.open_options((id, entry, whom), (player, seen), None, &mut Vec::new());
        let area = matches!(entry.spec.on, On::Area { .. });
        open.retain(|key| {
            let option = entry.spec.option(*key);
            area || option.is_some_and(|option| far <= option.radius + USE_SLACK)
        });
        open
    }

    fn fire_used(&mut self, player: u64, key: AskKey, at: [f32; 3]) {
        let asks = self
            .interactions
            .get(&key.0)
            .and_then(|entry| entry.spec.option(key.2))
            .is_some_and(|option| option.asks);
        self.fired.push(Fired::Used {
            key,
            player,
            at,
            asks,
        });
    }

    // --- The list of options --------------------------------------------------------------

    /// Show `player` the options of what they pressed, in the game's list menu.
    fn list(&mut self, player: u64, pressed: Pressed) {
        let Some(entry) = self.interactions.get(&pressed.interaction) else {
            return;
        };
        let title = entry.labels.get(&player).unwrap_or(&entry.spec.label);
        let (title, resource, version) = (title.clone(), entry.resource.clone(), entry.version);
        let rows = rows(entry, &pressed.options);
        self.replace(player, "replaced");
        let open = OpenMenu::new(resource, LIST, self.next_serial(), &rows);
        self.show_menu(
            player,
            OpenMenu {
                listed: Some(Listed {
                    interaction: pressed.interaction,
                    whom: pressed.whom,
                    at: pressed.at,
                    options: pressed.options,
                    version,
                }),
                ..open
            },
            &title,
            (rows, 0, Some(pressed.at)),
        );
    }

    /// The list `player` has open follows what is open to them: other rows, or it closes.
    pub(super) fn maintain_list(&mut self, view: &dyn View, player: u64, seen: &PlayerView) {
        let Some(listed) = self
            .players
            .get(&player)
            .and_then(|state| state.menu.as_ref()?.listed.as_ref())
        else {
            return;
        };
        let entry = self.interactions.get(&listed.interaction);
        let version = entry.map_or(listed.version, |entry| entry.version);
        let options = entry
            .and_then(|entry| {
                let at = self.place(view, (entry, listed.whom), (player, seen), Some(listed.at))?;
                let far = distance(seen.position?, at);
                let on = (listed.interaction, entry, listed.whom);
                Some(self.usable(on, (player, seen), far))
            })
            .unwrap_or_default();
        if options == listed.options && version == listed.version {
            return;
        }
        let rows = self
            .interactions
            .get(&listed.interaction)
            .map(|entry| rows(entry, &options))
            .unwrap_or_default();
        if !self.menu_rows(player, LIST, rows) {
            self.close_menu(Some(player), LIST, Closed::Back.word());
            return;
        }
        if let Some(state) = self.players.get_mut(&player)
            && let Some(listed) = state.menu.as_mut().and_then(|open| open.listed.as_mut())
        {
            (listed.options, listed.version) = (options, version);
        }
    }

    /// `player` chose row `row` of an interaction's list: the list closes and the option is used.
    /// The list was held against the world at the last step.
    pub(super) fn chose(&mut self, player: u64, listed: &Listed, row: u32) -> bool {
        self.close_menu(Some(player), LIST, Closed::Back.word());
        let option = listed.options.get(row as usize).copied().filter(|key| {
            self.interactions
                .get(&listed.interaction)
                .and_then(|entry| entry.spec.option(*key))
                .is_some_and(|option| option.enabled)
        });
        let Some(option) = option else {
            return false;
        };
        self.fire_used(player, (listed.interaction, listed.whom, option), listed.at);
        true
    }

    /// The interaction's list `player` has open as opening `serial`, when it is one.
    pub(super) fn listed(&self, player: u64, serial: u32) -> Option<Listed> {
        let open = self.players.get(&player)?.menu.as_ref()?;
        (open.serial == serial).then(|| open.listed.clone())?
    }
}

fn rows(entry: &Entry, options: &[u32]) -> Vec<Row> {
    options
        .iter()
        .filter_map(|key| entry.spec.option(*key))
        .map(|option| Row {
            label: option.label.clone(),
            description: option.description.clone(),
            disabled: !option.enabled,
            ..Row::default()
        })
        .collect()
}
