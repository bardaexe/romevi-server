// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' and shared entities' state on the wire (protocol 15): packed binary, sent as deltas.
//!
//! Every 50 ms a game sends its player's state and the state of the entities it simulates
//! ([`Sync`]), and the server answers with the state of the players and entities near it
//! ([`View`]). Both travel as QUIC datagrams on the `MOTION` lane (`datagram`): a sync in one,
//! a view in up to nine parts.
//!
//! **Packed.** A sample is quantized once ([`Packed`]): positions are the f32 bits, a heading
//! 1/65536 of a turn, velocities centimetres a second, vehicle rotations hundredths of a degree.
//! What two ends compare and keep is the packed form, so a delta's baseline is the same bytes on
//! both.
//!
//! **Deltas.** A player's entry starts with a mask of the parts it carries ([`part`]); a part
//! that did not change since the baseline is left out, so a player at rest costs two bytes. A
//! game names the last view it decoded (`ack`) and the server encodes against what it sent in
//! that view (`base`); the server names the last sample of the game's it decoded and the game
//! encodes its own against that. An end that no longer has the baseline asked for sends in
//! full (`base` 0). A view lists every player in range: one it no longer lists is out of range.
//!
//! **Entities** go the other way round: what a game knows of them after a view ([`Seen`]) is
//! what it knew after the view that view is a delta against, with the view's entries applied.
//! An entity that did not change since then is not in the view at all (a vehicle at rest costs
//! nothing); one that changed is sent as the parts that changed ([`entity_part`]); one the game
//! should forget (deleted, or out of range) is sent as removed. A full view (`base` 0) starts
//! from nothing. A game reports the entities it simulates ([`crate::entity::Report`]) only
//! when they changed since the sync the server last confirmed, each in full.

use std::time::Duration;

use crate::datagram::{SPACING, TAKEN_EARLY};

mod condition;
mod delta;
mod entities;
pub(crate) mod packed;
mod sync;
#[cfg(test)]
mod tests;
mod vehicle;
#[cfg(test)]
mod vehicle_detail_tests;
mod view;

pub use delta::Baselines;
pub use entities::{entity_changed, entity_entry_size};
pub use packed::{Packed, PackedCombat, PackedRide};
pub use sync::Sync;
pub use view::{MAX_VIEW, Seen, View};

/// The parts of a player's entry, as bits of its mask.
pub mod part {
    pub const POSITION: u8 = 1 << 0;
    pub const HEADING: u8 = 1 << 1;
    pub const VELOCITY: u8 = 1 << 2;
    /// Gait and action flags.
    pub const MOVE: u8 = 1 << 3;
    pub const MODEL: u8 = 1 << 4;
    pub const RIDE: u8 = 1 << 5;
    pub const COMBAT: u8 = 1 << 6;
    /// The player has no pose (loading, or gone from the world); nothing follows.
    pub const ABSENT: u8 = 1 << 7;
    pub const ALL: u8 = (1 << 7) - 1;
}

/// The parts of an entity's entry in a view, as bits of its mask.
pub mod entity_part {
    /// Its kind and model: sent when a game first learns of it.
    pub const SPAWN: u8 = 1 << 0;
    pub const POSITION: u8 = 1 << 1;
    pub const ROTATION: u8 = 1 << 2;
    pub const VELOCITY: u8 = 1 << 3;
    /// Engine and body health, the status flags and the doors.
    pub const STATUS: u8 = 1 << 4;
    /// The simulating player, the generation and what the simulating game takes up at it
    /// ([`crate::entity::Take`], protocol 31).
    pub const CONTROL: u8 = 1 << 5;
    /// What the server decided beside the body: a vehicle's seats, a ped's or an object's
    /// detail ([`crate::entity::Detail`]).
    pub const DETAIL: u8 = 1 << 6;
    /// A vehicle's detail is its seats.
    pub const SEATS: u8 = DETAIL;
    /// The game forgets it (deleted, or out of range); nothing follows.
    pub const REMOVED: u8 = 1 << 7;
    pub const ALL: u8 = (1 << 7) - 1;
}

/// The most entities one view carries entries for, and one sync reports.
pub const MAX_VIEW_ENTITIES: usize = 1024;
pub const MAX_REPORTS: usize = 16;
/// The bytes of one report: an id and a generation of at most 5 bytes each, and a full body.
pub const MAX_REPORT_BYTES: usize = 5 + 5 + 35;

/// How many views or samples an end keeps as baselines: 1.6 s at 40 a second.
pub const BASELINES: usize = 64;
/// How many every end keeps, the first of protocol 42 too: 1.6 s at 20 a second. One that is told
/// nothing of a faster pace is sent no delta against an older one ([`everyone_keeps`]).
pub const BASELINES_OF_ALL: u32 = 32;

/// Whether the other end still has the view or sample `behind` numbers before the next one, sent
/// `ago`, whichever it is: one that keeps few is sent no more than one every
/// [`SPACING`](crate::datagram::SPACING), and so many of those take longer.
pub fn everyone_keeps(behind: u32, ago: Duration) -> bool {
    behind <= BASELINES_OF_ALL || ago + TAKEN_EARLY < SPACING * BASELINES_OF_ALL
}

/// The largest entry: a full sample with a ride and an aim point.
pub const MAX_ENTRY: usize = 10 + 1 + 12 + 2 + 6 + 3 + 8 + 34 + 21;
