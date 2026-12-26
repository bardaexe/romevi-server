// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The events' frame: the server's word given to the start hook, the hosted event's script
//! watched, and what the server is told of it.

use romevi_game::script::events::{self, Kind, Word};
use romevi_game::script::{self, Thread};
use romevi_session::features::Features;
use romevi_session::order::EventAnswer;
use romevi_session::packet::{EventReport, ToServer};

use crate::game::Game;

use super::hosting::Leave;
use super::orders::{Order, STATE, State};

/// The kinds of event, each with a switch.
const KINDS: [Kind; 5] = [
    Kind::Crimes,
    Kind::Encounters,
    Kind::Police,
    Kind::Robberies,
    Kind::Activities,
];

/// Once a frame. `in_world`: the player is in the server's world.
pub(crate) fn tick(game: &Game, in_world: bool) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    let state = &mut *state;
    if state.reset {
        state.reset = false;
        if state.hosting.session_over() {
            leave(&Leave::SessionOver);
        }
    }
    if in_world {
        tell_support(state, romevi_game::hooks::starts::installed(game.image()));
    }
    while let Some(order) = state.orders.pop_front() {
        if let Some(why) = taken(state, order) {
            leave(&why);
        }
    }
    let features = crate::platform::features::current();
    events::tell(word(state, features.as_ref().filter(|_| in_world)));
    follow(state, || script::threads(game.image()));
}

/// Tell the server once a session whether this game can run events.
pub(super) fn tell_support(state: &mut State, supported: bool) {
    if state.support_told {
        return;
    }
    state.support_told = true;
    state
        .outgoing
        .push(ToServer::EventReport(EventReport::Support { supported }));
    if !supported {
        tracing::warn!("world events: this game build is not known; the game's events stay off");
    }
}

/// Take one order of the server's; why the hosted event has to leave, when it has to.
pub(super) fn taken(state: &mut State, order: Order) -> Option<Leave> {
    match order {
        Order::Word(word) => {
            state.word = Some(word);
            None
        }
        Order::Answer(EventAnswer {
            reference,
            event: Some(event),
            ..
        }) => {
            if state.hosting.accepted(reference, event) {
                tracing::info!("world events: the server took it as event {event}");
            }
            None
        }
        Order::Answer(answer) => state
            .hosting
            .refused(answer.reference)
            .then_some(Leave::Refused(answer.code)),
        Order::Entities(answer) => {
            state.answers.push(answer);
            None
        }
        Order::End(end) => state
            .hosting
            .ended_by_server(end.event)
            .then_some(Leave::Ended(end.reason)),
    }
}

/// What the start hook is told: nothing may start before the server said so, or outside its
/// world (no `features`).
pub(super) fn word(state: &State, features: Option<&Features>) -> Word {
    let (Some(said), Some(features)) = (&state.word, features) else {
        return Word::default();
    };
    let on = |kind: &Kind| match kind {
        Kind::Activities => features.activities,
        _ => features.system(kind.setting()),
    };
    Word {
        may_host: said.may_host && features.world_events && !state.hosting.holds(),
        kinds: KINDS
            .iter()
            .filter(|kind| on(kind))
            .map(|kind| kind.setting())
            .collect(),
        held: said.held.clone(),
    }
}

/// The hosted event is told to leave: free roam asks its script to exit, and ends it when it
/// stays.
fn leave(why: &Leave) {
    if let Some(hosted) = events::hosted() {
        tracing::info!(
            "world events: {} is told to leave ({why:?})",
            hosted.program.name
        );
    }
    events::leave();
}

/// The hosted event's script followed: a new one told to the server, one gone told as over.
/// `threads` reads the game's script threads; only while one is hosted.
fn follow(state: &mut State, threads: impl FnOnce() -> Vec<Thread>) {
    let Some(hosted) = events::hosted() else {
        return;
    };
    if !state.hosting.holds() {
        tracing::info!(
            "world events: hosting {} at {:08X} (thread {})",
            hosted.program.name,
            hosted.entry,
            hosted.thread
        );
        let started = state.hosting.started(hosted.program.hash, hosted.entry);
        state.outgoing.push(started);
        return;
    }
    if threads().iter().any(|thread| thread.id == hosted.thread) {
        return;
    }
    tracing::info!("world events: {} is over", hosted.program.name);
    events::over();
    state.outgoing.extend(state.hosting.over());
}
