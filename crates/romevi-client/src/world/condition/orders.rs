// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's condition orders, read on the session thread into the kept value.

use romevi_session::Order;

use super::with;

/// The server's orders of one turn: the newest condition wins.
pub(crate) fn orders(received: &[Order]) {
    for order in received {
        if let Order::Condition(told) = order {
            with(|kept| kept.told(told.flags));
        }
    }
}

/// The session started over: the condition is off until the server tells it again (what this
/// game applied is undone on the next check).
pub(crate) fn clear() {
    with(|kept| kept.told(0));
}
