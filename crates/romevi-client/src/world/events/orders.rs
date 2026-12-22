// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's word read, the packets to send, the session ended.

use std::collections::VecDeque;
use std::sync::Mutex;

use romevi_session::order::{EventAnswer, EventEnd, EventEntities, WorldEvents};
use romevi_session::packet::ToServer;

use super::hosting::Hosting;

/// Orders kept between frames.
const KEPT: usize = 64;

/// What the server said about the events.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Order {
    Word(WorldEvents),
    Answer(EventAnswer),
    End(EventEnd),
    Entities(EventEntities),
}

/// What the session thread and the frame share.
#[derive(Debug)]
pub(super) struct State {
    pub(super) orders: VecDeque<Order>,
    pub(super) outgoing: Vec<ToServer>,
    pub(super) hosting: Hosting,
    /// The answers to what was shared, for the step that shares (`super::share`).
    pub(super) answers: Vec<EventEntities>,
    /// What the server said last; none before it said anything.
    pub(super) word: Option<WorldEvents>,
    /// The server was told whether this game can run events.
    pub(super) support_told: bool,
    /// The session ended.
    pub(super) reset: bool,
}

impl State {
    pub(super) const fn new() -> Self {
        Self {
            orders: VecDeque::new(),
            outgoing: Vec::new(),
            hosting: Hosting::new(),
            answers: Vec::new(),
            word: None,
            support_told: false,
            reset: false,
        }
    }
}

pub(super) static STATE: Mutex<State> = Mutex::new(State::new());

/// The server's word on the events, if `order` is some.
pub(super) fn read(order: &romevi_session::Order) -> Option<Order> {
    match order {
        romevi_session::Order::WorldEvents(word) => Some(Order::Word(word.clone())),
        romevi_session::Order::EventAnswer(answer) => Some(Order::Answer(answer.clone())),
        romevi_session::Order::EventEnd(end) => Some(Order::End(end.clone())),
        romevi_session::Order::EventEntities(answer) => Some(Order::Entities(answer.clone())),
        _ => None,
    }
}

/// The session thread's share: the server's word.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    for order in received.iter().filter_map(read) {
        if state.orders.len() == KEPT {
            state.orders.pop_front();
        }
        state.orders.push_back(order);
    }
}

/// For the session thread: the packets to send.
pub(crate) fn requests() -> Vec<ToServer> {
    STATE
        .lock()
        .map(|mut state| std::mem::take(&mut state.outgoing))
        .unwrap_or_default()
}

/// The session ended: this game hosts nothing more, and tells the next server what it can do.
pub(crate) fn clear() {
    if let Ok(mut state) = STATE.lock() {
        state.orders.clear();
        state.outgoing.clear();
        state.answers.clear();
        state.word = None;
        state.support_told = false;
        state.reset = true;
    }
}
