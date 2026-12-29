// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own UI for server resources (`docs/design/GAME-UI.md`): interactions, the list
//! menu (a resource's menu or a dialog), notices and the objective line.
//!
//! The character switcher ([`switcher`]) is the game's own, with the characters resources give the player.
//!
//! The server decides; the game only shows and reports. Packets from the server are queued by
//! [`deliver`] (on the session's thread) and acted on in [`tick`] (on the game's); the reports
//! [`tick`] makes are sent by the session ([`requests`]). The game's parts behind [`Backend`]
//! and [`Screen`] use the title's functions checked against their bytes
//! (`romevi_game::ui`): one that does not match makes the feature unsupported, which the server
//! hears once a session (`ui.support`) and tells the resources that ask.
//!
//! How the game backends make a button prompt, a world interaction and a list menu with the
//! natives follows SixM (`mods/sixm/src/game_prompt.rs`, `game_interaction.rs`, `list_menu.rs`;
//! GPL-3.0-or-later), whose recipes come from VISE and vise-skate (MIT): the root `NOTICE.md`.

mod beside;
mod groups;
mod interactions;
mod menu;
mod models;
mod notices;
mod owner;
pub(crate) mod pause;
mod runner;
mod slots;
mod switcher;

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::ui::{interaction, list_menu, notice, prompt};
use romevi_session::gameui::{Support, Target};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::{Value, json};

use crate::game::Game;
use crate::world::registry;
use interactions::{Backend, Group, Handle, Interactions, Line, Located, Near, Spot, Style};
use menu::{Menus, Owner, Screen};
use runner::{Button, Shown};
pub(crate) use switcher::key_held;

/// The developer switch that shows every interaction at a place as a button prompt.
pub const POSITION_PROMPTS: &str = "ROMEVI_UI_POSITION_PROMPTS";

/// The game's "use" button.
const USE: u32 = 0x5181_713D;
/// The game's four buttons for what is at hand, in the order the options go on them: on a pad
/// Cross, Square, Triangle and Circle (A, X, Y and B).
const CONTEXT: [u32; 4] = [USE, 0xE3BF_959B, 0xD51B_784F, 0x3B24_C470];
/// The menu's buttons.
const MENU_UP: u32 = 0x911C_B09E;
const MENU_DOWN: u32 = 0x4403_F97F;
const MENU_ACCEPT: u32 = 0x43DB_F61F;
const MENU_CANCEL: u32 = 0x3085_88E6;
/// What the player's buttons do behind an open menu: attack, aim, enter a vehicle, melee, the
/// phone, and the use button (an interaction).
const HELD: [u32; 6] = [
    0x07CE_1E61,
    0xF84F_A74F,
    0xCEFD_9220,
    0xB2F3_77E8,
    0x4CF8_71D0,
    USE,
];
/// The runtime's `native_ui` bits for the game's own menu and its map.
const GAME_SCREENS: u32 = 0b11;

#[derive(Default)]
struct State {
    inbox: Vec<ToClient>,
    outbox: Vec<ToServer>,
    /// The session started again: what the game shows of the last one goes.
    reset: bool,
    /// What the server was told this game can show.
    support_told: Option<Support>,
    interactions: Interactions,
    models: models::Models,
    menus: Menus,
    notices: notices::Notices,
    objective: bool,
    pause: pause::Pause,
    switcher: switcher::Switcher,
    owner: owner::PhoneOwner,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

/// Whether a packet is this module's.
fn ours(packet: &ToClient) -> bool {
    matches!(
        packet,
        ToClient::UiInteractions { .. }
            | ToClient::UiMenu(_)
            | ToClient::UiMenuRows { .. }
            | ToClient::UiMenuClose { .. }
            | ToClient::UiDialog { .. }
            | ToClient::UiDialogClose { .. }
            | ToClient::UiNotice { .. }
            | ToClient::UiNoticeClear { .. }
            | ToClient::UiObjective { .. }
            | ToClient::PhoneOwner(_)
    ) || pause::ours(packet)
        || switcher::ours(packet)
}

/// Take a packet from the server; given back when it is not this module's.
pub(crate) fn deliver(packet: ToClient) -> Option<ToClient> {
    if !ours(&packet) {
        return Some(packet);
    }
    with(|state| state.inbox.push(packet));
    None
}

/// The reports for the server.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|state| std::mem::take(&mut state.outbox))
}

/// The session was taken back: everything shown goes, at the next tick.
pub(crate) fn clear() {
    with(|state| {
        state.inbox.clear();
        state.outbox.clear();
        state.reset = true;
        state.support_told = None;
    });
}

/// What this game can show.
fn support(image: &Image, pause: &pause::Pause) -> Support {
    Support {
        interactions: interaction::supported(image) && prompt::supported(image),
        menu: list_menu::supported(image),
        notices: notice::supported(image),
        objective: list_menu::supported(image),
        pause: pause.support(),
    }
}

fn position_prompts() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::platform::settings::switch(POSITION_PROMPTS))
}

/// Once a frame on the game's thread, after the shared entities and the other players.
pub(crate) fn tick(
    game: &Game,
    online: bool,
    in_world: bool,
    reading: Option<&crate::game::local::Reading>,
) {
    let image = game.image();
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(State::default);
    let player = reading.filter(|_| in_world).map(|r| r.position);
    let mut models = std::mem::take(&mut state.models);
    if state.interactions.on_models() {
        models.look(image, player, Instant::now());
    } else {
        models.forget();
    }
    let mut backend = Live {
        game,
        models: &models,
        player,
        labels_free: false,
    };
    let mut screen = List::new(game);
    if std::mem::take(&mut state.reset) {
        state.interactions.clear(&mut backend);
        state.menus.forget(Some(&mut screen as &mut dyn Screen));
        state.notices.clear(&mut notices::Live(game), None);
        if std::mem::take(&mut state.objective) {
            objective(game, None);
        }
        // SAFETY: on the game's thread, in the features' tick.
        unsafe { list_menu::give_all_back(image) };
        state.pause.clear(game);
        state.switcher.clear(game);
        state.owner.clear();
    }
    if !online {
        return;
    }
    // Again when it changes: pages may turn out to have no room.
    let support = support(image, &state.pause);
    if state.support_told != Some(support) {
        state.support_told = Some(support);
        if !support.complete() {
            tracing::warn!("this game cannot show all of the game's UI for resources: {support:?}");
        }
        state.outbox.push(ToServer::UiSupport(support));
    }
    let mut out = Vec::new();
    for packet in std::mem::take(&mut state.inbox) {
        match packet {
            ToClient::UiInteractions {
                set,
                remove,
                options,
            } => state.interactions.receive(set, &remove, options),
            ToClient::UiMenu(m) => {
                let highlight = m.highlight as usize;
                state
                    .menus
                    .open_menu(m.serial, &m.title, m.rows, highlight, m.at, &mut out);
            }
            ToClient::UiMenuRows {
                serial,
                before,
                rows,
            } => state.menus.rows(serial, before, rows),
            ToClient::UiMenuClose { serial } => state.menus.close(Owner::Menu(serial), &mut screen),
            ToClient::UiDialog {
                id,
                title,
                text,
                choices,
            } => state
                .menus
                .open_dialog(id, &title, &text, &choices, &mut out),
            ToClient::UiDialogClose { id } => state.menus.close(Owner::Dialog(id), &mut screen),
            ToClient::UiNotice {
                kind,
                title,
                text,
                ms,
            } => {
                let seconds = ms.map(|ms| ms as f32 / 1000.0);
                state
                    .notices
                    .show(&mut notices::Live(game), &kind, (&title, &text), seconds);
            }
            ToClient::UiNoticeClear { kind } => state
                .notices
                .clear(&mut notices::Live(game), kind.as_deref()),
            ToClient::UiObjective { text } => {
                state.objective = objective(game, text.as_deref()) && text.is_some();
            }
            ToClient::PhoneOwner(owner) => state.owner.receive(owner),
            packet if switcher::ours(&packet) => state.switcher.receive(packet),
            packet => state.pause.receive(packet),
        }
    }
    let now = Instant::now();
    state.menus.step(&mut screen, now, &mut out);
    for (title, text) in std::mem::take(&mut screen.cards) {
        let words = (title.as_str(), text.as_str());
        state
            .notices
            .show(&mut notices::Live(game), "card", words, None);
    }
    state.notices.step(&mut notices::Live(game), now);
    state.pause.tick(game, MENU_ACCEPT, now, &mut out);
    let in_the_world = reading.filter(|_| in_world);
    state.owner.step(game, &mut state.switcher, in_world, now);
    // Up before or after this frame's step: the accept that chooses is still down as it closes.
    let mut switching = state.switcher.is_up();
    state.switcher.step(game, in_the_world, now, &mut out);
    switching |= state.switcher.is_up();
    let near = Near {
        position: player,
        in_vehicle: reading.is_some_and(|r| r.vehicle.is_some()),
    };
    // An open menu has the labels a title is made with.
    backend.labels_free = state.menus.owner().is_none();
    let used = state
        .interactions
        .step(&mut backend, near, now, position_prompts());
    // While a menu or the switcher is open its accept is not a use.
    if state.menus.owner().is_none() && !switching {
        out.extend(used.into_iter().map(|used| ToServer::UiUsed {
            id: used.id,
            at: used.at,
            option: used.option,
        }));
    }
    state.outbox.extend(out);
    state.models = models;
}

/// A text object of lent label `slot`, as natives take it. Its arguments are an empty script
/// array: the game's zeroed buffer has a count of 0.
fn text_of(game: &Game, slot: usize) -> Option<i64> {
    let label = list_menu::label(slot)?;
    game.int(
        "_CREATE_LOCALIZED_TEXT",
        &[json!(0), json!(label as i32), Value::Null],
    )
    .filter(|text| *text != 0)
}

/// Show the objective line, or take it down; whether the game took it.
fn objective(game: &Game, text: Option<&str>) -> bool {
    let image = game.image();
    let Some(text) = text else {
        game.run("_UILOG_CLEAR_CACHED_OBJECTIVE", &[]);
        // SAFETY: on the game's thread, in the features' tick.
        unsafe { list_menu::give_back(image, list_menu::OBJECTIVE_LABEL, 1) };
        return true;
    };
    // SAFETY: as above.
    if let Err(error) =
        unsafe { list_menu::lend(image, list_menu::OBJECTIVE_LABEL, &[text.to_owned()]) }
    {
        tracing::warn!("the objective line: {error}");
        return false;
    }
    let Some(handle) = text_of(game, list_menu::OBJECTIVE_LABEL) else {
        tracing::warn!("the objective line: the game made no text");
        return false;
    };
    // The cell is the text object itself, which no buffer can stand for: the raw path.
    // SAFETY: the one cell is the object `_CREATE_LOCALIZED_TEXT` just made.
    unsafe { game.raw("UILOG_SET_CACHED_OBJECTIVE", &[handle as u64]) }.is_some()
        && game.run("_UILOG_PRINT_CACHED_OBJECTIVE", &[json!(0)])
}

/// What the player's buttons do behind an open menu, held for this frame.
fn hold_controls(game: &Game) {
    for action in HELD {
        game.run(
            "DISABLE_CONTROL_ACTION",
            &[json!(0), json!(action), json!(true)],
        );
    }
}

/// The interactions' game: natives and the title's text functions.
struct Live<'g, 'a> {
    game: &'g Game<'a>,
    models: &'g models::Models,
    player: Option<[f32; 3]>,
    /// Whether the menu's labels can be lent for a moment.
    labels_free: bool,
}

impl Live<'_, '_> {
    /// Button prompt `button` of the screen.
    fn prompt(&self, button: usize, line: &Line) -> Option<Handle> {
        let (game, image) = (self.game, self.game.image());
        let action = CONTEXT.get(button)?;
        let handle = game.int("_UI_PROMPT_REGISTER_BEGIN", &[])?;
        let h = json!(handle);
        let made = game.run("_UI_PROMPT_SET_TYPE", &[h.clone(), json!(7)])
            && game.run("_UI_PROMPT_SET_TYPE", &[h.clone(), json!(17)])
            && game.run("_UI_PROMPT_SET_CONTROL_ACTION", &[h.clone(), json!(action)])
            && game.run("_UI_PROMPT_SET_STANDARD_MODE", &[h.clone(), json!(0)])
            // SAFETY: on the game's thread, in the features' tick.
            && unsafe { prompt::set_words(image, handle as i32, &line.words) }
            && game.run("_UI_PROMPT_REGISTER_END", std::slice::from_ref(&h));
        if !made {
            game.run("_UI_PROMPT_DELETE", &[h]);
            return None;
        }
        if line.greyed {
            game.run("_UI_PROMPT_SET_ENABLED", &[h, json!(false)]);
        }
        Some(Handle::Prompt(handle as i32))
    }

    /// The game's plain interaction.
    fn plain(&self, spot: &Spot, line: &Line) -> Option<Handle> {
        let game = self.game;
        let mut args = vec![json!(interaction::PLAIN as i32)];
        args.extend(groups::place(spot));
        args.extend([json!(false), json!(0), json!(false)]);
        let id = game.int("_REGISTER_STANDALONE_INTERACTION", &args)? as i32;
        if id == 0 {
            return None;
        }
        if !groups::say(game, id, line) {
            game.run("_UNREGISTER_STANDALONE_INTERACTION", &[json!(id)]);
            return None;
        }
        Some(Handle::Interaction(id))
    }
}

impl Backend for Live<'_, '_> {
    fn locate(&mut self, target: &Target) -> Option<Located> {
        let (entity, offset) = match *target {
            Target::Position(position) => {
                return Some(Located {
                    position,
                    entity: None,
                });
            }
            Target::Model { model, offset } => {
                return Some(Located {
                    position: self.models.nearest(model, offset, self.player?)?,
                    entity: None,
                });
            }
            Target::Entity { id, offset } => {
                let id = romevi_session::entity::EntityId::new(u64::from(id))?;
                (registry::shared_local(id)?, offset)
            }
            Target::Player { id, offset } => {
                // SAFETY: on the game's thread, in the features' tick.
                let ped = unsafe { registry::player_ped(self.game.image(), id) }?;
                (ped, offset)
            }
        };
        if !self.game.valid(entity) {
            return None;
        }
        let position = self.game.vector(
            "GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS",
            &[
                crate::game::entity(entity),
                crate::game::motion::vector(offset),
            ],
        )?;
        Some(Located {
            position,
            entity: Some(entity),
        })
    }

    fn person(&mut self, entity: u128) -> bool {
        groups::person(self.game, entity)
    }

    fn beside(&mut self, entity: u128) -> Option<([[f32; 3]; 2], [f32; 3])> {
        let vehicle = crate::game::entity(entity);
        let one = std::slice::from_ref(&vehicle);
        if !self.game.bool("IS_ENTITY_A_VEHICLE", one) {
            return None;
        }
        let model = self.game.int("GET_ENTITY_MODEL", one)? as u64;
        let image = self.game.image();
        let body = romevi_game::entities::model::size(image, image.base, model)?;
        let player = crate::game::motion::vector(self.player?);
        let from = "GET_OFFSET_FROM_ENTITY_GIVEN_WORLD_COORDS";
        Some((body, self.game.vector(from, &[vehicle, player])?))
    }

    fn open(&mut self, style: Style, spot: &Spot) -> Option<Group> {
        let id = match style {
            Style::Alone | Style::Buttons => 0,
            Style::Things | Style::Focus => groups::open(self.game, style, spot)?,
        };
        Some(Group {
            style,
            spot: *spot,
            id,
        })
    }

    fn button(&mut self, group: &Group, button: usize, line: &Line) -> Option<Handle> {
        match group.style {
            Style::Alone => self.plain(&group.spot, line),
            Style::Buttons => self.prompt(button, line),
            Style::Things | Style::Focus => groups::option(self.game, group, button, line),
        }
    }

    fn change(&mut self, handle: Handle, line: &Line) -> bool {
        match handle {
            Handle::Interaction(id) => {
                groups::say(self.game, id, line);
                true
            }
            Handle::Prompt(_) => false,
        }
    }

    fn hide(&mut self, handle: Handle) -> bool {
        match handle {
            Handle::Interaction(id) => groups::hide(self.game, id),
            Handle::Prompt(handle) => {
                self.game.run("_UI_PROMPT_DELETE", &[json!(handle)]);
                false
            }
        }
    }

    fn title(&mut self, group: &Group, title: &str) -> bool {
        // Only the focus has a place for a name.
        if group.style != Style::Focus {
            return true;
        }
        let (game, image) = (self.game, self.game.image());
        if !self.labels_free || !list_menu::supported(image) {
            return false;
        }
        // SAFETY: on the game's thread, in the features' tick.
        if unsafe { list_menu::lend(image, 0, &[title.to_owned()]) }.is_err() {
            return false;
        }
        // The game copies the words: the label is given back at once.
        let named = text_of(game, 0).is_some_and(|text| groups::name(game, group.id, text));
        // SAFETY: as above.
        unsafe { list_menu::give_back(image, 0, 1) };
        named
    }

    fn close(&mut self, group: &Group, buttons: &[Handle]) {
        if matches!(group.style, Style::Things | Style::Focus) {
            groups::close(self.game, group);
            return;
        }
        for handle in buttons {
            match handle {
                Handle::Interaction(id) => self
                    .game
                    .run("_UNREGISTER_STANDALONE_INTERACTION", &[json!(id)]),
                Handle::Prompt(id) => self.game.run("_UI_PROMPT_DELETE", &[json!(id)]),
            };
        }
    }

    fn alive(&mut self, group: &Group, buttons: &[Handle]) -> bool {
        if matches!(group.style, Style::Things | Style::Focus) {
            return groups::alive(self.game, group.id);
        }
        buttons.iter().all(|handle| match handle {
            Handle::Interaction(id) => self.game.bool("IS_PLAYER_CONTROL_ON", &[json!(id)]),
            Handle::Prompt(id) => self.game.bool("_UI_PROMPT_IS_VALID", &[json!(id)]),
        })
    }

    fn down(&mut self, handle: Handle) -> bool {
        match handle {
            Handle::Interaction(id) => self
                .game
                .bool("_GET_HAS_INTERACTION_BEEN_COMPLETED", &[json!(id)]),
            Handle::Prompt(handle) => self.game.bool("_UI_PROMPT_IS_PRESSED", &[json!(handle)]),
        }
    }
}

/// The game's list menu.
struct List<'g, 'a> {
    game: &'g Game<'a>,
    /// What a menu says on a card (a title and a text), for the notices.
    cards: Vec<(String, String)>,
}

impl<'g, 'a> List<'g, 'a> {
    fn new(game: &'g Game<'a>) -> Self {
        Self {
            game,
            cards: Vec::new(),
        }
    }

    fn take_down(&self) {
        self.game.run("_CLOSE_LIST_MENU", &[]);
        self.game.run("_TASK_CLEAR_LIST_MENU_ITEMS", &[]);
    }
}

impl Screen for List<'_, '_> {
    fn show(
        &mut self,
        rows: &[Shown],
        highlight: usize,
        at: Option<[f32; 3]>,
    ) -> Result<(), String> {
        let (game, image) = (self.game, self.game.image());
        self.take_down();
        let mut words = Vec::new();
        for row in rows {
            words.push(row.text.clone());
            words.extend(row.subtext.clone());
        }
        // SAFETY: on the game's thread, in the features' tick.
        unsafe { list_menu::lend(image, 0, &words) }?;
        let failed = |why: String| {
            self.take_down();
            // SAFETY: as above.
            unsafe { list_menu::give_back(image, 0, list_menu::MENU_LABELS) };
            Err(why)
        };
        let mut slot = 0;
        for (index, row) in rows.iter().enumerate() {
            let Some(text) = text_of(game, slot) else {
                return failed(format!("row {index}: the game made no text"));
            };
            slot += 1;
            let flags = [json!(true), json!(true), json!(true), json!(-1)];
            let inserted = match &row.subtext {
                Some(_) => {
                    let Some(subtext) = text_of(game, slot) else {
                        return failed(format!("row {index}: the game made no second line"));
                    };
                    slot += 1;
                    let mut args = vec![json!(text), json!(subtext)];
                    args.extend(flags);
                    game.run("_INSERT_LIST_MENU_ITEM_WITH_SUBTEXT", &args)
                }
                None => {
                    let mut args = vec![json!(text)];
                    args.extend(flags);
                    game.run("_INSERT_LIST_MENU_ITEM", &args)
                }
            };
            if !inserted {
                return failed(format!("row {index}: the game took no row"));
            }
            if !row.enabled {
                game.run(
                    "_UPDATE_LIST_MENU_ITEM_STATE",
                    &[json!(false), json!(index)],
                );
            }
        }
        game.run("_SET_ENTITY_LIST_MENU_HIGHLIGHT", &[json!(highlight)]);
        let at = crate::game::motion::vector(at.unwrap_or_default());
        if !game.run("_OPEN_LIST_MENU_AT_COORDS", &[at, json!(0.0), json!(0)]) {
            return failed("the menu did not open".into());
        }
        Ok(())
    }

    fn highlight(&mut self, row: usize) {
        self.game
            .run("_SET_ENTITY_LIST_MENU_HIGHLIGHT", &[json!(row)]);
    }

    fn close(&mut self) {
        self.take_down();
        // SAFETY: on the game's thread, in the features' tick.
        unsafe { list_menu::give_back(self.game.image(), 0, list_menu::MENU_LABELS) };
    }

    fn pressed(&mut self) -> Option<Button> {
        [
            (MENU_UP, Button::Up),
            (MENU_DOWN, Button::Down),
            (MENU_ACCEPT, Button::Accept),
            (MENU_CANCEL, Button::Back),
        ]
        .into_iter()
        .find(|(action, _)| {
            self.game
                .bool("IS_CONTROL_JUST_PRESSED", &[json!(0), json!(action)])
        })
        .map(|(_, button)| button)
    }

    fn busy(&mut self) -> bool {
        crate::prompts::native_ui() & GAME_SCREENS != 0
    }

    fn hold_controls(&mut self) {
        hold_controls(self.game);
    }

    fn card(&mut self, title: &str, text: &str) {
        self.cards.push((title.into(), text.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_session_hears_again_what_this_game_can_show() {
        with(|state| state.support_told = Some(Support::ALL));
        clear();
        assert!(with(|state| state.support_told.is_none()));
    }

    #[test]
    fn only_the_ui_packets_are_taken() {
        assert!(ours(&ToClient::UiObjective { text: None }));
        assert!(ours(&ToClient::UiMenuClose { serial: 1 }));
        assert!(!ours(&ToClient::Cancel {
            resource: "a".into(),
            task: 1
        }));
    }
}
