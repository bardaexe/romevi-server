// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server is told of the player's phone: what it can do, and what the player does in it.

use romevi_session::packet::ToServer;
use romevi_session::phone::{Kind, Support, Target};

use super::{State, convert};
use crate::platform::phone_apps;

/// The most reports kept for the server between two of its sends.
const MOST_REPORTS: usize = 64;

pub(super) fn report(state: &mut State, packet: ToServer) {
    if state.outbox.len() < MOST_REPORTS {
        state.outbox.push(packet);
    }
}

/// Once a session: what this game's phone can do.
pub(super) fn support(state: &mut State) {
    if std::mem::replace(&mut state.support_sent, true) {
        return;
    }
    let support = romevi_game::phone::support();
    report(
        state,
        ToServer::PhoneSupport(Support {
            apps: support.apps,
            pictures: support.pictures,
        }),
    );
}

/// What the player did in the phone. Under an app with something of its own to show it is that
/// app's: the home screen it lies on hears the same buttons.
pub(super) fn events(state: &mut State, events: &[romevi_game::phone::Event]) {
    if phone_apps::is_open() {
        return;
    }
    for event in events.iter().filter_map(convert::event) {
        if let (Kind::Opened, Target::App(app)) = (event.kind, &event.app) {
            phone_apps::launch(*app);
        }
        report(state, ToServer::PhoneEvent(event));
    }
}
