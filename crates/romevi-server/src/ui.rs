// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own UI for server resources (`Interaction`, `Menu`, `Dialog`, `player:Notify`;
//! their Lua is `romevi-script`'s `api/interaction.lua`, `menu.lua`, `dialog.lua` and
//! `notice.lua`, their primitives `resources/ui_api.rs`): one registry of what the resources
//! asked to show, what each player's game was sent, and the checks of what the games report.
//!
//! The game shows and reports; the server decides. A game reports "interaction `id` was used",
//! "row `n` of the menu of opening `serial` was chosen" or "dialog `id` was answered `n`"; the
//! registry raises a hook only when that holds against what it sent and the world as the server
//! sees it ([`Registry::used`], [`Registry::selected`], [`Registry::answered`]). Nothing a menu
//! shows (a price, an item) comes back from the game.
//!
//! The registry is plain logic over a [`View`] of the world (players' places, life, buckets;
//! entities' places), so it is tested without a server. The resources' host drives it: the
//! scripts' calls, the games' packets, a maintain step every [`MAINTAIN_EVERY`]; what it wants
//! sent is taken with [`Registry::take_out`] and what resources should hear with
//! [`Registry::take_fired`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::packet::ToClient;
use romevi_session::ui::{self as wire, Closed, Row, Support, Target};

/// How often the host runs [`Registry::maintain`].
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(100);
/// The interactions a game is sent: those within this many metres of its player.
pub(crate) const STREAM_RADIUS: f32 = 60.0;
/// How far past an interaction's radius a use still counts (the server's place for a player
/// lags their game's).
pub(crate) const USE_SLACK: f32 = 2.0;
/// The shortest time between two uses of one interaction by one player.
pub(crate) const MIN_USE_GAP: Duration = Duration::from_millis(250);
/// How far a player may go from where a menu hangs before it closes.
pub(crate) const MENU_REACH: f32 = 5.0;
/// Highlight reports a player's game may make in a second.
pub(crate) const HIGHLIGHTS_PER_SECOND: usize = 5;
/// Notices a player may be sent in a second.
pub(crate) const NOTICES_PER_SECOND: usize = 10;
/// The interactions a server has at most, and one resource, unless `interaction_limit` and
/// `interaction_resource_limit` say otherwise.
pub(crate) const DEFAULT_LIMIT: usize = 2048;
pub(crate) const DEFAULT_RESOURCE_LIMIT: usize = 256;
/// The most either setting takes.
pub(crate) const MAX_LIMIT: usize = 65_536;

/// A player as the registry needs them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlayerView {
    /// Where the server last had them; none before their first report.
    pub position: Option<[f32; 3]>,
    pub alive: bool,
    /// Their game confirmed a spawn and they were not taken out since.
    pub spawned: bool,
    pub bucket: u32,
    pub in_vehicle: bool,
}

/// A shared entity as the registry needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EntityView {
    pub position: [f32; 3],
    pub bucket: u32,
}

/// The world as the server has it now.
pub(crate) trait View {
    fn player(&self, id: u64) -> Option<PlayerView>;
    fn entity(&self, id: u32) -> Option<EntityView>;
    /// Every player connected.
    fn players(&self) -> Vec<u64>;
}

/// What an interaction is, as a resource made it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spec {
    pub target: Target,
    pub label: String,
    pub hold: u32,
    pub radius: f32,
    pub enabled: bool,
    /// Only these players see it; none: everyone.
    pub visible_to: Option<BTreeSet<u64>>,
    /// Only players in this routing bucket see it; none: every bucket.
    pub bucket: Option<u32>,
    pub facing: bool,
    pub on_foot: bool,
}

impl Spec {
    /// The spec with its words cleaned and its numbers in their ranges.
    pub(crate) fn checked(mut self) -> Self {
        self.label = wire::clean(&self.label, wire::MAX_LABEL);
        self.hold = match self.hold {
            0 => 0,
            hold => hold.clamp(wire::MIN_HOLD, wire::MAX_HOLD),
        };
        self.radius = if self.radius.is_finite() {
            self.radius.clamp(wire::MIN_RADIUS, wire::MAX_RADIUS)
        } else {
            1.5
        };
        self
    }
}

struct Entry {
    resource: String,
    spec: Spec,
    /// Per player: enabled or not, over `spec.enabled`.
    overrides: BTreeMap<u64, bool>,
    /// Counts every change, so a game is sent it again.
    version: u64,
}

/// Where a menu hangs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    Position([f32; 3]),
    Entity(u32),
    Player(u64),
    Interaction(u32),
}

struct OpenMenu {
    resource: String,
    menu: u32,
    serial: u32,
    disabled: Vec<bool>,
    at: Option<Anchor>,
    highlights: VecDeque<Instant>,
}

struct OpenDialog {
    resource: String,
    id: u32,
    choices: u32,
    deadline: Option<Instant>,
}

#[derive(Default)]
struct PlayerUi {
    /// The interactions this player's game has, and the version it was sent.
    sent: BTreeMap<u32, u64>,
    /// When they last used each interaction (a use that counted).
    uses: BTreeMap<u32, Instant>,
    menu: Option<OpenMenu>,
    dialog: Option<OpenDialog>,
    notices: VecDeque<Instant>,
    /// What their game said it can show; everything until it says.
    support: Option<Support>,
}

impl PlayerUi {
    fn support(&self) -> Support {
        self.support.unwrap_or(Support::ALL)
    }
}

/// What resources are to hear, as the hooks' ids and arguments.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fired {
    /// `Interaction.OnUsed(interaction, player)`.
    Used { id: u32, player: u64 },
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
}

impl Fired {
    /// The hook's id and its arguments, as `Runtime::fire` takes them.
    pub(crate) fn hook(&self) -> (&'static str, Vec<serde_json::Value>) {
        use serde_json::json;
        match *self {
            Fired::Used { id, player } => ("Interaction.OnUsed", vec![json!(id), json!(player)]),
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
        }
    }
}

/// The internal hook `Dialog.Ask`'s promises listen on.
pub(crate) const DIALOG_ANSWERED: &str = "romevi:dialogAnswered";

/// Why a call was refused, as the Lua API returns it.
pub(crate) type Refused = &'static str;

/// One registry for the server.
#[derive(Default)]
pub(crate) struct Registry {
    next_id: u32,
    next_serial: u32,
    next_menu: u32,
    interactions: BTreeMap<u32, Entry>,
    players: BTreeMap<u64, PlayerUi>,
    out: Vec<(u64, ToClient)>,
    fired: Vec<Fired>,
    /// Uses that did not count since the last [`Registry::take_refused`], for the log.
    refused: u64,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn plus(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Registry {
    fn next_id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    /// A new menu's id, unique on the server (hooks are fired to every resource by it).
    pub(crate) fn new_menu_id(&mut self) -> u32 {
        self.next_menu = self.next_menu.wrapping_add(1).max(1);
        self.next_menu
    }

    fn next_serial(&mut self) -> u32 {
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        self.next_serial
    }

    fn player(&mut self, id: u64) -> &mut PlayerUi {
        self.players.entry(id).or_default()
    }

    fn send(&mut self, player: u64, packet: ToClient) {
        // A game that takes nothing does not grow the server's memory.
        if self.out.len() >= 8192 {
            self.out.remove(0);
        }
        self.out.push((player, packet));
    }

    /// What is to be sent, to whom, oldest first.
    pub(crate) fn take_out(&mut self) -> Vec<(u64, ToClient)> {
        std::mem::take(&mut self.out)
    }

    /// What resources are to hear, oldest first.
    pub(crate) fn take_fired(&mut self) -> Vec<Fired> {
        std::mem::take(&mut self.fired)
    }

    /// How many uses did not count since the last call.
    pub(crate) fn take_refused(&mut self) -> u64 {
        std::mem::take(&mut self.refused)
    }

    // --- Interactions ---------------------------------------------------------------------

    /// A new interaction of `resource`: its id, or `'limit'` past `limits` (the server's, the
    /// resource's).
    pub(crate) fn create(
        &mut self,
        resource: &str,
        spec: Spec,
        limits: (usize, usize),
    ) -> Result<u32, Refused> {
        let mine = self
            .interactions
            .values()
            .filter(|entry| entry.resource == resource)
            .count();
        if self.interactions.len() >= limits.0 || mine >= limits.1 {
            return Err("limit");
        }
        let id = loop {
            let id = self.next_id();
            if !self.interactions.contains_key(&id) {
                break id;
            }
        };
        self.interactions.insert(
            id,
            Entry {
                resource: resource.to_owned(),
                spec: spec.checked(),
                overrides: BTreeMap::new(),
                version: 1,
            },
        );
        Ok(id)
    }

    /// Whether interaction `id` is still there (and `resource`'s, when given).
    pub(crate) fn exists(&self, id: u32, resource: Option<&str>) -> bool {
        self.interactions
            .get(&id)
            .is_some_and(|entry| resource.is_none_or(|r| entry.resource == r))
    }

    /// Change interaction `id` of `resource`; false when it is gone.
    pub(crate) fn update(&mut self, resource: &str, id: u32, spec: Spec) -> bool {
        let Some(entry) = self
            .interactions
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
        else {
            return false;
        };
        let spec = spec.checked();
        if entry.spec != spec {
            entry.spec = spec;
            entry.version += 1;
        }
        true
    }

    /// Enable or disable interaction `id` for one player (none: their override goes).
    pub(crate) fn enable_for(
        &mut self,
        resource: &str,
        id: u32,
        player: u64,
        enabled: Option<bool>,
    ) -> bool {
        let Some(entry) = self
            .interactions
            .get_mut(&id)
            .filter(|entry| entry.resource == resource)
        else {
            return false;
        };
        match enabled {
            Some(enabled) => entry.overrides.insert(player, enabled),
            None => entry.overrides.remove(&player),
        };
        true
    }

    /// Delete interaction `id` of `resource`.
    pub(crate) fn delete(&mut self, resource: &str, id: u32) -> bool {
        if !self.exists(id, Some(resource)) {
            return false;
        }
        self.interactions.remove(&id);
        true
    }

    /// Where interaction `id` is now; none when its entity or player is not.
    pub(crate) fn position_of(&self, view: &dyn View, id: u32) -> Option<[f32; 3]> {
        target_position(view, &self.interactions.get(&id)?.spec.target)
    }

    /// Whether `player` sees interaction `entry` (not counting distance).
    fn shown_to(entry: &Entry, player: u64, seen: &PlayerView, view: &dyn View) -> bool {
        let spec = &entry.spec;
        let enabled = entry
            .overrides
            .get(&player)
            .copied()
            .unwrap_or(spec.enabled);
        let bucket = match spec.target {
            Target::Position(_) => Some(seen.bucket),
            Target::Entity { id, .. } => view.entity(id).map(|e| e.bucket),
            Target::Player { id, .. } => (id != player)
                .then(|| view.player(id).map(|p| p.bucket))
                .flatten(),
        };
        enabled
            && seen.spawned
            && seen.alive
            && !(spec.on_foot && seen.in_vehicle)
            && spec
                .visible_to
                .as_ref()
                .is_none_or(|to| to.contains(&player))
            && spec.bucket.is_none_or(|b| b == seen.bucket)
            && bucket == Some(seen.bucket)
    }

    /// The game of `player` used interaction `id`: whether it counts (and `OnUsed` is raised).
    pub(crate) fn used(&mut self, view: &dyn View, now: Instant, player: u64, id: u32) -> bool {
        let counts = (|| {
            let seen = view.player(player)?;
            let entry = self.interactions.get(&id)?;
            if !Self::shown_to(entry, player, &seen, view) {
                return None;
            }
            let at = target_position(view, &entry.spec.target)?;
            if distance(seen.position?, at) > entry.spec.radius + USE_SLACK {
                return None;
            }
            let gap = Duration::from_millis(u64::from(entry.spec.hold)).max(MIN_USE_GAP);
            let last = self
                .players
                .get(&player)
                .and_then(|state| state.uses.get(&id).copied());
            if last.is_some_and(|last| now.saturating_duration_since(last) < gap) {
                return None;
            }
            Some(())
        })()
        .is_some();
        if counts {
            self.player(player).uses.insert(id, now);
            self.fired.push(Fired::Used { id, player });
        } else {
            self.refused += 1;
        }
        counts
    }

    // --- Menus ----------------------------------------------------------------------------

    fn anchor_position(&self, view: &dyn View, at: Anchor) -> Option<[f32; 3]> {
        match at {
            Anchor::Position(position) => Some(position),
            Anchor::Entity(id) => view.entity(id).map(|e| e.position),
            Anchor::Player(id) => view.player(id).and_then(|p| p.position),
            Anchor::Interaction(id) => self.position_of(view, id),
        }
    }

    /// Whether `player` can be shown a menu or a dialog now.
    fn reachable(&self, view: &dyn View, player: u64) -> Result<PlayerView, Refused> {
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
        let disabled = rows.iter().map(|row| row.disabled).collect();
        self.player(player).menu = Some(OpenMenu {
            resource: resource.to_owned(),
            menu,
            serial,
            disabled,
            at,
            highlights: VecDeque::new(),
        });
        self.send(
            player,
            ToClient::UiMenu(wire::Menu {
                serial,
                title: wire::clean(title, wire::MAX_LABEL),
                rows,
                highlight,
                at: at_position,
            }),
        );
        Ok(serial)
    }

    /// Close what `player` has open in the game's list menu (a menu, a dialog), as `reason`.
    fn replace(&mut self, player: u64, reason: &'static str) {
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

    fn current(&mut self, player: u64, serial: u32) -> Option<&mut OpenMenu> {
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

    // --- Notices --------------------------------------------------------------------------

    /// A notice for `player`: `'gone'`, `'unsupported'` or `'limit'` (past
    /// [`NOTICES_PER_SECOND`]) when not sent.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn notify(
        &mut self,
        view: &dyn View,
        now: Instant,
        player: u64,
        kind: &str,
        title: &str,
        text: &str,
        ms: Option<u32>,
    ) -> Result<(), Refused> {
        view.player(player).ok_or("gone")?;
        let state = self.player(player);
        if !state.support().notices {
            return Err("unsupported");
        }
        while state
            .notices
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1))
        {
            state.notices.pop_front();
        }
        if state.notices.len() >= NOTICES_PER_SECOND {
            return Err("limit");
        }
        state.notices.push_back(now);
        self.send(
            player,
            ToClient::UiNotice {
                kind: kind.to_owned(),
                title: wire::clean(title, wire::MAX_LABEL),
                text: wire::clean(text, wire::MAX_TEXT),
                ms: ms.map(|ms| ms.clamp(wire::MIN_NOTICE_MS, wire::MAX_NOTICE_MS)),
            },
        );
        Ok(())
    }

    /// Take down `player`'s notices, of one kind or all.
    pub(crate) fn clear_notices(
        &mut self,
        view: &dyn View,
        player: u64,
        kind: Option<&str>,
    ) -> Result<(), Refused> {
        view.player(player).ok_or("gone")?;
        if !self.player(player).support().notices {
            return Err("unsupported");
        }
        self.send(
            player,
            ToClient::UiNoticeClear {
                kind: kind.map(str::to_owned),
            },
        );
        Ok(())
    }

    /// `player`'s objective line (none clears it).
    pub(crate) fn objective(
        &mut self,
        view: &dyn View,
        player: u64,
        text: Option<&str>,
    ) -> Result<(), Refused> {
        view.player(player).ok_or("gone")?;
        if !self.player(player).support().objective {
            return Err("unsupported");
        }
        self.send(
            player,
            ToClient::UiObjective {
                text: text
                    .map(|text| wire::clean(text, wire::MAX_TEXT))
                    .filter(|text| !text.is_empty()),
            },
        );
        Ok(())
    }

    // --- The games, the resources, the world ----------------------------------------------

    /// What `player`'s game said it can show.
    pub(crate) fn support(&mut self, player: u64, support: Support) {
        let state = self.player(player);
        state.support = Some(support);
        if !support.interactions {
            // Taken away in the game at the next maintain; nothing more is sent.
            state.sent.clear();
        }
    }

    /// `player`'s game reconnected: it has nothing of what was sent; their menu and dialog end
    /// as if they left, and their interactions are sent again.
    pub(crate) fn reconnected(&mut self, player: u64) {
        self.end_player(player);
        self.players.remove(&player);
    }

    /// `player` left.
    pub(crate) fn left(&mut self, player: u64) {
        self.end_player(player);
        self.players.remove(&player);
        for entry in self.interactions.values_mut() {
            entry.overrides.remove(&player);
        }
    }

    fn end_player(&mut self, player: u64) {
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
            .filter(|(_, entry)| match entry.spec.target {
                Target::Position(_) => false,
                Target::Entity { id, .. } => view.entity(id).is_none(),
                Target::Player { id, .. } => view.player(id).is_none(),
            })
            .map(|(id, _)| *id)
            .collect();
        for id in lost {
            self.interactions.remove(&id);
        }
        for player in connected {
            let Some(seen) = view.player(player) else {
                continue;
            };
            self.maintain_menu(view, now, player, &seen);
            self.stream(view, player, &seen);
        }
    }

    fn maintain_menu(&mut self, view: &dyn View, now: Instant, player: u64, seen: &PlayerView) {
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

    /// Send `player`'s game the interactions near them, nearest first, and take away the others.
    fn stream(&mut self, view: &dyn View, player: u64, seen: &PlayerView) {
        let support = self
            .players
            .get(&player)
            .map_or(Support::ALL, PlayerUi::support);
        let mut wanted: Vec<(f32, u32)> = Vec::new();
        if support.interactions
            && let Some(position) = seen.position
        {
            for (id, entry) in &self.interactions {
                if !Self::shown_to(entry, player, seen, view) {
                    continue;
                }
                let Some(at) = target_position(view, &entry.spec.target) else {
                    continue;
                };
                let far = distance(position, at);
                if far <= STREAM_RADIUS {
                    wanted.push((far, *id));
                }
            }
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wanted.truncate(wire::MAX_SENT_INTERACTIONS);
        let wanted: BTreeMap<u32, u64> = wanted
            .into_iter()
            .filter_map(|(_, id)| Some((id, self.interactions.get(&id)?.version)))
            .collect();
        let sent = self
            .players
            .get(&player)
            .map(|s| s.sent.clone())
            .unwrap_or_default();
        let set: Vec<wire::Interaction> = wanted
            .iter()
            .filter(|(id, version)| sent.get(id) != Some(version))
            .filter_map(|(id, _)| {
                let entry = self.interactions.get(id)?;
                Some(wire::Interaction {
                    id: *id,
                    target: entry.spec.target,
                    label: entry.spec.label.clone(),
                    hold: entry.spec.hold,
                    radius: entry.spec.radius,
                    facing: entry.spec.facing,
                    on_foot: entry.spec.on_foot,
                })
            })
            .collect();
        let remove: Vec<u32> = sent
            .keys()
            .filter(|id| !wanted.contains_key(id))
            .copied()
            .collect();
        if set.is_empty() && remove.is_empty() {
            return;
        }
        self.player(player).sent = wanted;
        self.send(player, ToClient::UiInteractions { set, remove });
    }
}

/// Where a target is now.
fn target_position(view: &dyn View, target: &Target) -> Option<[f32; 3]> {
    match *target {
        Target::Position(position) => Some(position),
        Target::Entity { id, offset } => view.entity(id).map(|e| plus(e.position, offset)),
        Target::Player { id, offset } => view
            .player(id)
            .and_then(|p| p.position)
            .map(|p| plus(p, offset)),
    }
}

/// Rows with their words cleaned, at most [`wire::MAX_ROWS`].
fn clean_rows(rows: Vec<Row>) -> Vec<Row> {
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

#[cfg(test)]
mod tests;
