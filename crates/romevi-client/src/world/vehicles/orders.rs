// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's answers and orders read, what to ask it and what to
//! report taken.

use romevi_session::entity::{EntityId, Report};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;

use super::copies::VEHICLES;

pub(super) const PROPOSAL: &str = "romevi:proposal";

pub(super) const SEAT: &str = "romevi:seat";

pub(super) const SEAT_ORDER: &str = "romevi:seatOrder";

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
    /// A resource puts the player in a seat (none: out).
    Put { entity: EntityId, seat: Option<i8> },
}

pub(crate) fn read(event: &Event) -> Option<Order> {
    let body = event.args.first()?;
    let whole = |name: &str| body.get(name)?.as_u64();
    let entity = |name: &str| EntityId::new(whole(name)?);
    let seat = |name: &str| {
        body.get(name)?
            .as_i64()
            .and_then(|seat| i8::try_from(seat).ok())
    };
    match event.name.as_str() {
        PROPOSAL => Some(Order::Proposal {
            reference: u32::try_from(whole("reference")?).ok()?,
            entity: entity("entity"),
            code: whole("code").unwrap_or(0) as u32,
        }),
        SEAT => Some(Order::Seat {
            entity: entity("entity")?,
            seat: seat("seat")?,
            granted: body.get("granted")?.as_bool()?,
            code: whole("code").unwrap_or(0) as u32,
        }),
        SEAT_ORDER => Some(Order::Put {
            entity: entity("entity")?,
            seat: seat("seat"),
        }),
        _ => None,
    }
}

/// The session thread's share: the server's answers and orders.
pub(crate) fn orders(events: &[Event]) {
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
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
    if let Ok(mut vehicles) = VEHICLES.lock() {
        vehicles.orders.clear();
        vehicles.outgoing.clear();
        vehicles.reports.clear();
        vehicles.reset = true;
    }
}

/// The player is in another routing bucket now (`romevi:world` names it): the copies of the
/// cars they brought in stay in the old bucket's world, so they go when they leave the view,
/// and those let go of just before go too. Taken up with the next frame.
pub(crate) fn moved() {
    if let Ok(mut vehicles) = VEHICLES.lock() {
        vehicles.moved = true;
    }
}
