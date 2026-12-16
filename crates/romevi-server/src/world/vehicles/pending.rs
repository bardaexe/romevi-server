// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A decision the resources are asked about first: a vehicle proposed, a seat, a pickup.
use romevi_session::PlayerId;
use romevi_session::entity::{Body, EntityId};

/// A decision the resources are asked about first.
#[derive(Debug)]
pub(crate) enum Pending {
    Propose {
        player: PlayerId,
        connection: u64,
        reference: u32,
        model: u64,
        body: Body,
        seat: i8,
    },
    Seat {
        player: PlayerId,
        connection: u64,
        entity: EntityId,
        seat: i8,
    },
    /// A pickup the player's game takes (phase 4, `crate::world::objects`).
    Pickup {
        player: PlayerId,
        connection: u64,
        entity: EntityId,
        model: u64,
    },
}

impl Pending {
    pub(crate) fn player(&self) -> PlayerId {
        match self {
            Self::Propose { player, .. }
            | Self::Seat { player, .. }
            | Self::Pickup { player, .. } => *player,
        }
    }

    pub(crate) fn connection(&self) -> u64 {
        match self {
            Self::Propose { connection, .. }
            | Self::Seat { connection, .. }
            | Self::Pickup { connection, .. } => *connection,
        }
    }
}
