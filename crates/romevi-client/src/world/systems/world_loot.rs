// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `world_loot` off: the items the game lays out in its world (drugs, jewellery, cash,
//! guns, ammunition, armour, bags to search, ...) are not there to take, and its safes are empty, so no
//! player gets goods the server never handed out. The game has no spawner to stop: such an item
//! is an object of the map that the game turns into something to take when the player comes near
//! ([`romevi_game::world_loot`]). So, at a look every [`LOOK_EVERY`]:
//!
//! - **An item** is hidden (`SET_ENTITY_VISIBLE`). The game's own step that makes objects
//!   something to take passes over a hidden one, so it is stopped there and not after a player
//!   took it. One the game had made so already is closed as well (`SET_PICKUP_NOT_LOOTABLE`).
//! - **A safe** stays where it is, since it is part of the room and a resource may build its own
//!   robbery on it, and is given the state the game's scripts give a safe already robbed
//!   (`_SET_ROBBERY_SAFE_STATE`, `empty_safe`). The native refuses a safe that is not part of a
//!   loaded robbery place: such a one holds nothing, and it is asked again at the next look.
//!
//! Only the map's own objects are touched: what a resource or a script makes, what people drop
//! (`weapon_drops`), and what somebody holds are not. On again, the items still loaded are shown
//! and the safes hold what the game chooses for them; the rest never knew.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::map_objects::{self, OBJECT};
use romevi_game::pools::Untrusted;
use romevi_game::world_loot::{self, EMPTY_SAFE, GAMES_SAFE, Item, Look, Models};
use serde_json::{Value, json};

use crate::game::{Game, native};

/// The system's name.
pub(super) const SYSTEM: &str = "world_loot";
/// How often the world's items are looked for: an item is loaded well before a player who
/// comes to it can take it.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// Items hidden, shown or emptied at one look; the rest wait for the next.
pub(super) const MOST_AT_ONCE: usize = 64;
/// How often the log says what was done, while anything changed.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// What was done here and not given back, by pool handle (a slot and its generation). Kept from
/// one session to the next, as the bodies' marks: the next server's `on` gives it back.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Held {
    pub(super) hidden: BTreeSet<u32>,
    pub(super) emptied: BTreeSet<u32>,
}

impl Held {
    fn is_empty(&self) -> bool {
        self.hidden.is_empty() && self.emptied.is_empty()
    }
}

/// What the log says: items hidden and safes emptied in all, and, at the last look, the objects
/// of the same models left alone, by owner.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Done {
    hidden: u32,
    emptied: u32,
    others: BTreeMap<u8, u32>,
}

impl Done {
    const NOTHING: Self = Self {
        hidden: 0,
        emptied: 0,
        others: BTreeMap::new(),
    };
}

/// What this module keeps between frames.
pub(super) struct State {
    pub(super) held: Held,
    models: Option<Models>,
    pub(super) looked: Option<Instant>,
    /// The last reason the object pool was not trusted.
    refused: Option<Untrusted>,
    /// What was done, what the last line said, and when.
    done: Done,
    logged: Done,
    written: Option<Instant>,
}

impl State {
    pub(super) const NEW: Self = Self {
        held: Held {
            hidden: BTreeSet::new(),
            emptied: BTreeSet::new(),
        },
        models: None,
        looked: None,
        refused: None,
        done: Done::NOTHING,
        logged: Done::NOTHING,
        written: None,
    };

    /// The session ended: the next server's setting is carried out at its first frame, and the
    /// log counts from nothing. What is still held stays known, so that the next server's `on`
    /// gives it back; the models are the game's data, the same on every server.
    pub(super) fn forget_server(&mut self) {
        *self = Self {
            held: std::mem::take(&mut self.held),
            models: self.models.take(),
            ..Self::NEW
        };
    }
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

/// What a look does with one object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Hide(Item),
    Show(Item),
    Empty(Item),
    Refill(Item),
}

/// The steps after `look` with the system `on` or off, at most [`MOST_AT_ONCE`]. An item the
/// game shows is hidden, also one hidden before; only what was done here is given back. What
/// `held` names and the look no longer finds is forgotten.
pub(super) fn steps(on: bool, held: &mut Held, look: &Look) -> Vec<Step> {
    let handles = |items: &[Item]| -> BTreeSet<u32> { items.iter().map(|i| i.handle).collect() };
    let (items, safes) = (handles(&look.items), handles(&look.safes));
    held.hidden.retain(|handle| items.contains(handle));
    held.emptied.retain(|handle| safes.contains(handle));
    let item = |item: &Item| match (on, held.hidden.contains(&item.handle)) {
        (false, _) if item.visible => Some(Step::Hide(*item)),
        (true, true) => Some(Step::Show(*item)),
        _ => None,
    };
    let safe = |safe: &Item| match (on, held.emptied.contains(&safe.handle)) {
        (false, false) => Some(Step::Empty(*safe)),
        (true, true) => Some(Step::Refill(*safe)),
        _ => None,
    };
    // The safes first: there are few, and one the game refuses is asked again at every look.
    let mut steps: Vec<Step> = look.safes.iter().filter_map(safe).collect();
    steps.extend(look.items.iter().filter_map(item));
    steps.truncate(MOST_AT_ONCE);
    steps
}

/// Once a frame in free roam: a look when one is due, with the system `on` or off. Nothing is
/// read on a server that never turned it off.
pub(super) fn tick(game: &Game, on: bool, now: Instant) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    if on && state.held.is_empty() {
        return;
    }
    let due = |at: Instant| now.saturating_duration_since(at) >= LOOK_EVERY;
    if !state.looked.is_none_or(due) {
        return;
    }
    state.looked = Some(now);
    carry_out(game, on, &mut state);
    write_log(&mut state, now);
}

/// One look, and its steps.
fn carry_out(game: &Game, on: bool, state: &mut State) {
    let Some(look) = look(game, state) else {
        return;
    };
    state.done.others.clone_from(&look.others);
    for step in steps(on, &mut state.held, &look) {
        match step {
            Step::Hide(item) => {
                let Some(object) = script_value(game, &item) else {
                    continue;
                };
                // Somebody's: a map object can be held, too.
                if game.bool(native!("IS_ENTITY_ATTACHED"), std::slice::from_ref(&object)) {
                    continue;
                }
                show(game, &object, false);
                if state.held.hidden.insert(item.handle) {
                    state.done.hidden += 1;
                }
            }
            Step::Show(item) => {
                if let Some(object) = script_value(game, &item) {
                    show(game, &object, true);
                }
                state.held.hidden.remove(&item.handle);
            }
            Step::Empty(safe) => {
                let object = script_value(game, &safe);
                if object.is_some_and(|object| safe_state(game, object, EMPTY_SAFE)) {
                    state.held.emptied.insert(safe.handle);
                    state.done.emptied += 1;
                }
            }
            Step::Refill(safe) => {
                if let Some(object) = script_value(game, &safe) {
                    safe_state(game, object, GAMES_SAFE);
                }
                state.held.emptied.remove(&safe.handle);
            }
        }
    }
}

/// The map's items and safes now; none when this build or its data cannot be read.
fn look(game: &Game, state: &mut State) -> Option<Look> {
    let image = game.image();
    if !world_loot::supported(image) {
        return None;
    }
    let known = state.models.take();
    let first = known.is_none();
    state.models = world_loot::models(image, image.base, known);
    let models = state.models.as_ref()?;
    if first {
        tracing::info!(
            "systems: world loot: {} models of the game give something",
            models.count()
        );
    }
    match world_loot::look(image, image.base, map_objects::table(image.base), models) {
        Ok(look) => {
            state.refused = None;
            Some(look)
        }
        // A pool read while the game changed it: read again next time.
        Err(Untrusted::Changed) => None,
        Err(why) => {
            if state.refused.replace(why) != Some(why) {
                tracing::warn!("systems: world loot: the object pool is not trusted: {why}");
            }
            None
        }
    }
}

/// The object as natives take it: its script value, made only for an object something is done to.
fn script_value(game: &Game, item: &Item) -> Option<Value> {
    // SAFETY: from the frame's systems step, inside the framework's script scope on the game's
    // main thread; `item` is live (this frame's look found it in the pool).
    let value = unsafe { romevi_game::hooks::entity_value(game.image(), item.address, OBJECT) }?;
    Some(crate::game::entity(value))
}

/// Show an item and let it be taken, or hide it and close it.
fn show(game: &Game, object: &Value, shown: bool) {
    game.run(
        native!("SET_ENTITY_VISIBLE"),
        &[object.clone(), json!(shown)],
    );
    game.run(
        native!("SET_PICKUP_NOT_LOOTABLE"),
        &[object.clone(), json!(!shown)],
    );
}

/// Give a safe the state `state`; false when the game says it is none of a loaded place's.
fn safe_state(game: &Game, object: Value, state: u32) -> bool {
    game.bool(native!("_SET_ROBBERY_SAFE_STATE"), &[object, json!(state)])
}

/// What was done, once a [`LOG_EVERY`] while anything changed.
fn write_log(state: &mut State, now: Instant) {
    let wait = |at: Instant| now.saturating_duration_since(at) < LOG_EVERY;
    let counts = |done: &Done| (done.hidden, done.emptied);
    if counts(&state.done) == counts(&state.logged) || state.written.is_some_and(wait) {
        return;
    }
    state.written = Some(now);
    state.logged = state.done.clone();
    let Done {
        hidden,
        emptied,
        others,
    } = &state.done;
    tracing::info!(
        "systems: world loot: {hidden} items hidden, {emptied} safes emptied so far; left alone \
         now, by owner: {others:?}"
    );
}

/// Once a frame while the game leaves a server for another: what is held is given back, a few
/// at a time.
pub(super) fn give_back(game: &Game) {
    if let Ok(mut state) = STATE.lock()
        && !state.held.is_empty()
    {
        carry_out(game, true, &mut state);
    }
}

/// Whether an item is still hidden or a safe still emptied for a server.
pub(super) fn holds() -> bool {
    STATE.lock().is_ok_and(|state| !state.held.is_empty())
}

/// The session ended ([`State::forget_server`]).
pub(super) fn clear() {
    if let Ok(mut state) = STATE.lock() {
        state.forget_server();
    }
}
