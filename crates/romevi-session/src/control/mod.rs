// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game's seat on one server reads: the answer to joining, the roster, and the players'
//! state on the datagram lane with the deltas it builds on. The connection that asks for them is
//! `romevi_link::Connection`.

mod join;
mod roster;
mod sync;

pub use join::{Answer, HELD_EVERY, Held, MAX_HELD_MESSAGE, held_line, parse_answer, parse_joined};
pub use roster::{Snapshot, parse_snapshot};
pub use sync::{Deltas, Update};
