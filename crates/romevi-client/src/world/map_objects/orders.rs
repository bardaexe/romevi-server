// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's orders read, the reports to send, and what a session
//! that ended or a bucket change forgets.

use std::sync::{LazyLock, Mutex};

use romevi_session::Order;
use romevi_session::map_object::MapObject;
use romevi_session::packet::ToServer;

use super::watch::Watch;

/// What the frame and the session thread share.
#[derive(Default)]
pub(super) struct State {
    pub(super) watch: Watch,
    /// The server's word, not taken by the frame yet.
    pub(super) inbox: Vec<MapObject>,
    /// Forget everything at the next frame.
    pub(super) clear: bool,
    pub(super) log: super::game::Log,
}

pub(super) static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

/// The objects of an order `mapObjects`; none for another order.
pub(crate) fn read(order: &Order) -> Option<Vec<MapObject>> {
    let Order::MapObjects(objects) = order else {
        return None;
    };
    Some(objects.objects.clone())
}

/// The session thread's share: the server's word on objects of the map.
pub(crate) fn orders(received: &[Order]) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    for objects in received.iter().filter_map(read) {
        state.inbox.extend(objects);
    }
}

/// For the session thread: the objects that turned broken or looted here.
pub(crate) fn requests() -> Vec<ToServer> {
    STATE
        .lock()
        .map(|mut state| {
            std::mem::take(&mut state.watch.outgoing)
                .into_iter()
                .map(ToServer::MapObject)
                .collect()
        })
        .unwrap_or_default()
}

/// The session ended: that server's word goes.
pub(crate) fn clear() {
    if let Ok(mut state) = STATE.lock() {
        state.inbox.clear();
        state.watch.outgoing.clear();
        state.clear = true;
    }
}

/// Whether a state of a server is still wanted or shown here.
pub(crate) fn holds() -> bool {
    STATE
        .lock()
        .is_ok_and(|state| !state.inbox.is_empty() || state.watch.holds())
}

/// The player is in another routing bucket: the old bucket's word goes, and the new one's comes.
pub(crate) fn moved() {
    clear();
}
