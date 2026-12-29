// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's answers and orders read, what to ask it and what to
//! report taken.

use romevi_session::entity::{EntityId, Report};
use romevi_session::packet::ToServer;

use super::copies::VEHICLES;

/// Orders kept between frames.
pub(super) const KEPT: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Order {
    Proposal {
        reference: u32,
        entity: Option<EntityId>,
        code: u32,
    },
    Seat {
        entity: EntityId,
        seat: i8,
        granted: bool,
        code: u32,
    },
    /// A resource puts the player in a seat (none: out, jumping out at once with `jump`).
    Put {
        entity: EntityId,
        seat: Option<i8>,
        jump: bool,
    },
}

/// `TASK_LEAVE_VEHICLE`'s `flags` that get the player out at once, the vehicle moving or not:
/// out of a seat the server refused, and when a resource takes them out with `jump`.
pub(super) const LEAVE_AT_ONCE: i32 = 16;

/// `TASK_LEAVE_VEHICLE`'s `flags` for a resource's order out: none, the game's own way out (a
/// moving vehicle stops first), or [`LEAVE_AT_ONCE`] with `jump`.
pub(super) fn leave_flags(jump: bool) -> i32 {
    i32::from(jump) * LEAVE_AT_ONCE
}

/// The server's order, if it is about vehicles and names an entity this game can hold.
pub(crate) fn read(order: &romevi_session::Order) -> Option<Order> {
    let entity = |entity: u32| EntityId::new(u64::from(entity));
    match order {
        romevi_session::Order::Proposal(proposal) => Some(Order::Proposal {
            reference: proposal.reference,
            entity: entity(proposal.entity),
            code: proposal.code,
        }),
        romevi_session::Order::Seat(seat) => Some(Order::Seat {
            entity: entity(seat.entity)?,
            seat: seat.seat,
            granted: seat.granted,
            code: seat.code,
        }),
        romevi_session::Order::SeatOrder(put) => Some(Order::Put {
            entity: entity(put.entity)?,
            seat: put.seat,
            jump: put.jump,
        }),
        _ => None,
    }
}

/// The session thread's share: the server's answers and orders.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    super::tank::orders(received);
    super::parts_game::orders(received);
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return;
    };
    for order in received.iter().filter_map(read) {
        if vehicles.orders.len() == KEPT {
            vehicles.orders.pop_front();
        }
        vehicles.orders.push_back(order);
    }
}

/// For the session thread: what to ask the server.
pub(crate) fn requests() -> Vec<ToServer> {
    VEHICLES
        .lock()
        .map(|mut vehicles| std::mem::take(&mut vehicles.outgoing))
        .unwrap_or_default()
        .into_iter()
        .chain(super::parts_game::support())
        .collect()
}

/// For the session thread: the state of the vehicles this game simulates, as last read.
pub(crate) fn reports() -> Vec<Report> {
    VEHICLES
        .lock()
        .map(|vehicles| vehicles.reports.clone())
        .unwrap_or_default()
}

/// The session ended: that server's vehicles go with the next frame.
pub(crate) fn clear() {
    super::tank::clear();
    super::parts_game::clear();
    if let Ok(mut vehicles) = VEHICLES.lock() {
        vehicles.orders.clear();
        vehicles.outgoing.clear();
        vehicles.reports.clear();
        vehicles.reset = true;
    }
}

/// The player is in another routing bucket now (the world order names it): the copies of the
/// cars they brought in stay in the old bucket's world, so they go when they leave the view,
/// and those let go of just before go too. Taken up with the next frame.
pub(crate) fn moved() {
    if let Ok(mut vehicles) = VEHICLES.lock() {
        vehicles.moved = true;
    }
}
