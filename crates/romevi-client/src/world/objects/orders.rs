// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's answers to claims read, the claims to send and the
//! reports taken.

use romevi_session::entity::{EntityId, Report};
use romevi_session::packet::ToServer;

use super::copies::OBJECTS;

/// Answers kept between frames.
pub(super) const KEPT: usize = 64;

/// The server's answer to a claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    pub entity: EntityId,
    pub granted: bool,
    pub code: u32,
}

/// The server's answer to a claim, if `order` is one and names an object this game can hold.
pub(crate) fn read(order: &romevi_session::Order) -> Option<Answer> {
    let romevi_session::Order::Pickup(pickup) = order else {
        return None;
    };
    Some(Answer {
        entity: EntityId::new(u64::from(pickup.entity))?,
        granted: pickup.granted,
        code: pickup.code,
    })
}

/// The session thread's share: the server's answers.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    let Ok(mut objects) = OBJECTS.lock() else {
        return;
    };
    for answer in received.iter().filter_map(read) {
        if objects.answers.len() == KEPT {
            objects.answers.pop_front();
        }
        objects.answers.push_back(answer);
    }
}

/// For the session thread: the claims to send.
pub(crate) fn requests() -> Vec<ToServer> {
    OBJECTS
        .lock()
        .map(|mut objects| std::mem::take(&mut objects.outgoing))
        .unwrap_or_default()
}

/// For the session thread: the state of the props this game simulates.
pub(crate) fn reports() -> Vec<Report> {
    OBJECTS
        .lock()
        .map(|objects| objects.reports.clone())
        .unwrap_or_default()
}

/// The session ended: that server's objects go with the next frame.
pub(crate) fn clear() {
    if let Ok(mut objects) = OBJECTS.lock() {
        objects.answers.clear();
        objects.outgoing.clear();
        objects.reports.clear();
        objects.reset = true;
    }
}
