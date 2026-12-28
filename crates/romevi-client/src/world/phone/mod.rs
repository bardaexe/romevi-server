// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own phone for server resources ([`romevi_session::phone`]): what the server's
//! resources put in this player's phone, and what the player does in it.
//!
//! The server decides; the game shows and reports. The order `phone` is the whole of what the
//! phone shows of the resources and is applied when it differs from the last
//! ([`romevi_game::phone::apply`]); a picture (`phonePicture`) goes into the game's picture store
//! one a frame, so no frame is long. Once a session the game says what its phone can do
//! (`phone.support`); it reports how the player holds the phone when that changes
//! (`phone.state`) and what they did in it (`phone.event`). The phone the server keeps for the
//! player (`phoneModels`) is pinned in the game ([`model`]). While a resource's page is on the
//! phone's screen (`crate::platform::phone_screen`) every app of the phone under it is taken.

mod convert;
mod diagnostic;
mod leave;
pub(crate) mod model;
#[cfg(test)]
mod tests;
mod under_page;

pub(crate) use leave::{holds, leave};

use std::collections::VecDeque;
use std::sync::Mutex;

use base64::Engine;
use romevi_session::Order;
use romevi_session::packet::ToServer;
use romevi_session::phone::{Picture, Setup, Support};

use crate::game::Game;
use crate::game::local::Reading;

/// The most reports kept for the server between two of its sends.
const MOST_REPORTS: usize = 64;

#[derive(Default)]
struct State {
    /// The setup the server sent last, and the one the game shows.
    wanted: Option<Setup>,
    applied: Option<Setup>,
    /// Pictures still to go into the game's store, one a frame.
    pictures: VecDeque<Picture>,
    outbox: Vec<ToServer>,
    support_sent: bool,
    /// The phone state the server was told last.
    told: Option<i32>,
    /// Pictures put into the game's store in this game run: the store has no way to take one
    /// out, so they stay for the run.
    pictures_given: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(work: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    work(state.get_or_insert_with(State::default))
}

/// The server's phone orders, from the session's thread.
pub(crate) fn orders(received: &[Order]) {
    let mut setups = Vec::new();
    let mut pictures = Vec::new();
    for order in received {
        match order {
            Order::Phone(setup) => setups.push(setup.clone()),
            Order::PhonePicture(picture) => pictures.push(picture.clone()),
            _ => {}
        }
    }
    if setups.is_empty() && pictures.is_empty() {
        return;
    }
    with(|state| {
        state.pictures.extend(pictures);
        if let Some(setup) = setups.pop() {
            state.wanted = Some(setup);
        }
    });
}

/// The reports for the server.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|state| std::mem::take(&mut state.outbox))
}

/// The session ended: the next server says again what the phone shows.
pub(crate) fn clear() {
    with(|state| {
        state.wanted = Some(Setup::default());
        state.pictures.clear();
        state.outbox.clear();
        state.support_sent = false;
        state.told = None;
    });
}

fn report(state: &mut State, packet: ToServer) {
    if state.outbox.len() < MOST_REPORTS {
        state.outbox.push(packet);
    }
}

/// The game system that turns the phone off (`phone` in `server.toml`).
const PHONE_SYSTEM: &str = "phone";

/// Once a frame on the game's thread. `online`: the player has a seat on the server.
pub(crate) fn tick(game: &Game, online: bool, reading: Option<&Reading>) {
    let image = game.image();
    romevi_game::phone::hide_story(online);
    romevi_game::phone::tick(image);
    let mut guard = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = guard.get_or_insert_with(State::default);
    if let Some(picture) = state.pictures.pop_front() {
        load(&picture);
        state.pictures_given += 1;
    }
    // On a server, before its first setup, the empty one: the stock Contacts stays hidden. The
    // `phone` game system off: none of the resources' apps until it is on again.
    let wanted = match (&state.wanted, online) {
        (Some(_), _) if switched_off() => Some(Setup::default()),
        (Some(setup), _) => Some(setup.clone()),
        (None, true) => Some(Setup::default()),
        (None, false) => None,
    };
    // A resource's page on the phone's screen: the stock phone under it opens nothing, but the
    // stock app the page keeps there once the page lets it.
    let wanted = under_page::held(wanted);
    if wanted.is_some() && wanted != state.applied {
        let setup = wanted.unwrap_or_default();
        let game_setup = convert::setup(&setup, diagnostic::on());
        if let Err(error) = romevi_game::phone::apply(&game_setup) {
            tracing::warn!("phone: the resources' apps are not shown: {error}");
        }
        state.applied = Some(setup);
    }
    let events = romevi_game::phone::take_events();
    let now = reading.map_or(romevi_session::phone::AWAY, |reading| reading.phone);
    if diagnostic::on() {
        let contacts = convert::stock_id(romevi_session::phone::CONTACTS);
        if events.iter().any(|event| {
            event.kind == romevi_game::phone::Kind::Opened && Some(event.stock) == contacts
        }) {
            diagnostic::opened(game, now);
        }
        diagnostic::tick();
    }
    if !online {
        return;
    }
    if !state.support_sent {
        state.support_sent = true;
        let support = romevi_game::phone::support();
        report(
            state,
            ToServer::PhoneSupport(Support {
                apps: support.apps,
                pictures: support.pictures,
            }),
        );
    }
    for event in events {
        if let Some(event) = convert::event(&event) {
            report(state, ToServer::PhoneEvent(event));
        }
    }
    if state.told != Some(now) {
        state.told = Some(now);
        report(state, ToServer::PhoneState { state: now });
    }
}

/// One picture into the game's store.
fn load(picture: &Picture) {
    let png = match base64::engine::general_purpose::STANDARD.decode(&picture.png) {
        Ok(png) => png,
        Err(error) => {
            tracing::warn!("phone: picture {} is not base64: {error}", picture.name);
            return;
        }
    };
    if let Err(error) = romevi_game::phone::picture(&picture.name, &png) {
        tracing::warn!("phone: picture {} not loaded: {error}", picture.name);
    }
}

/// Whether the server switched the `phone` game system off for this game.
fn switched_off() -> bool {
    crate::platform::features::current()
        .is_some_and(|features| features.systems.get(PHONE_SYSTEM) == Some(&false))
}
