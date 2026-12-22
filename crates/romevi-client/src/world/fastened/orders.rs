// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's fastening orders, read on the session thread into the kept table.

use romevi_session::Order;

use super::with;

/// The server's orders of one turn, in order: each sets and clears fastenings.
pub(crate) fn orders(received: &[Order]) {
    for order in received {
        if let Order::Fastened(told) = order {
            with(|kept| kept.told(told));
        }
    }
}

/// The session started over: nothing is fastened until the server tells it again (what this
/// game attached is let go on the next check).
pub(crate) fn clear() {
    with(|kept| kept.forget());
}
