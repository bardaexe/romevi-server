// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The apps of the game's phone that show something of a server's own (`romevi_session::phone::
//! apps`): the open one's page on the phone's screen, and the player's hands on it.
//!
//! The phone (`crate::world::phone`) says which app the player launched
//! (`crate::platform::phone_apps`); its page, a resource's or the framework's list ([`list`]), is
//! then a view of the pages' host like a page in the world, drawn on the phone's screen
//! (`crate::pages::compose`). The phone's own buttons are the page's presses ([`open`]), back may
//! be taken by the page but always ends at the home screen ([`back`]), the mouse is where the
//! phone's screen is ([`pointer`]), and the keyboard and the mouse are given as to every page
//! (`crate::pages::host`). The app closes when the phone is put away.

mod back;
mod list;
mod open;
mod pointer;
mod state;

use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use romevi_session::packet::ToClient;
use romevi_session::phone::Kind;
use serde_json::Value;

use crate::game::Game;
use crate::pages::dui;
use crate::platform::{phone_apps as shared, phone_screen as screen};
use state::State;

pub(crate) use pointer::pointed;

/// How the calls of an app's page to the framework itself start.
pub(crate) const CALLS: &str = "phone:";

/// The most calls of a page kept from one frame to the next.
const MOST_CALLS: usize = 32;

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Take a packet from the server; given back when it is not this module's.
pub(crate) fn deliver(packet: ToClient) -> Option<ToClient> {
    if !matches!(
        packet,
        ToClient::PhoneApps { .. } | ToClient::PhoneView(_) | ToClient::PhoneApp { .. }
    ) {
        return Some(packet);
    }
    held().get_or_insert_with(State::default).inbox.push(packet);
    None
}

/// The open app's page, of `resource`, called the framework: from the thread that hears the host.
pub(crate) fn called(resource: &str, name: &str, body: Value) {
    let mut held = held();
    let Some(state) = held.as_mut() else { return };
    let name = name.strip_prefix(CALLS).unwrap_or(name);
    // What the player did in a list is said by the framework's own page alone.
    let own = matches!(name, "act" | "ready");
    if (!own || resource == list::RESOURCE) && state.calls.len() < MOST_CALLS {
        state.calls.push((name.to_owned(), body));
    }
}

/// The session ended, or starts over: no app is open, and the next server says what there is.
pub(crate) fn clear() {
    let state = held().take();
    if state.is_some_and(|state| state.open.is_some()) {
        dui::close_app();
    }
    shared::set_open(None);
}

/// Whether an app of a server's is still here.
pub(crate) fn holds() -> bool {
    held()
        .as_ref()
        .is_some_and(|state| state.open.is_some() || !state.apps.is_empty())
}

/// Once a frame on the game's thread, after the phone's own step. `online`: the player has a seat.
pub(crate) fn tick(game: &Game, online: bool) {
    let mut held = held();
    let state = held.get_or_insert_with(State::default);
    let now = Instant::now();
    if online {
        state.tell_support();
    }
    for packet in std::mem::take(&mut state.inbox) {
        state.receive(packet);
    }
    let in_hand = online && screen::out();
    if let Some(app) = shared::take_launched() {
        if in_hand {
            state.open(app, now);
        } else {
            tracing::warn!("phone: app {app} was opened, but the phone is not in the hand");
        }
    }
    if in_hand && let Some(app) = state.wanted.take() {
        state.close();
        state::say_event(Kind::Opened, app);
        state.open(app, now);
    }
    if !in_hand {
        state.close();
    }
    state.step(game, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_phones_packets_are_taken() {
        let other = ToClient::NuiReply {
            id: 1,
            status: 200,
            body: Value::Null,
        };
        assert!(deliver(other).is_some());
    }
}
