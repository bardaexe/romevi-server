// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's seat on one server: joining, the roster, its requests on the control stream, and
//! the players' state on the datagram lane.

mod join;
mod requests;
mod roster;
mod sync;

pub use join::{Connection, connect};
pub use roster::{Snapshot, parse_snapshot};
pub use sync::Update;
