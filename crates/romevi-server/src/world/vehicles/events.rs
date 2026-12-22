// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The events of shared vehicles: a model as scripts see it, an order to a seat, a seat taken.
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::{Value, json};

use super::ENTERED;
use romevi_session::order::{Order, SeatOrder};

/// A model key as scripts see it: the same 64 bits, as Lua's integer.
pub(crate) fn model_value(model: u64) -> i64 {
    model as i64
}

pub(crate) fn event(name: &str, body: Value) -> Option<Event> {
    Event::new(name, vec![body]).ok()
}

/// A player's game puts them in `seat` of `entity`, or (none) out of it.
pub(crate) fn seat_order(entity: EntityId, seat: Option<i8>) -> Order {
    Order::SeatOrder(SeatOrder {
        entity: entity.get(),
        seat,
        jump: false,
    })
}

/// The order that takes the player out of `entity`, jumping out at once with `jump`.
pub(crate) fn leave_order(entity: EntityId, jump: bool) -> Order {
    Order::SeatOrder(SeatOrder {
        entity: entity.get(),
        seat: None,
        jump,
    })
}

pub(crate) fn entered(
    player: PlayerId,
    entity: EntityId,
    seat: i8,
    from: Option<(EntityId, i8)>,
) -> Option<(u64, Event)> {
    let from = from.filter(|(id, _)| *id == entity).map(|(_, seat)| seat);
    event(
        ENTERED,
        json!({"vehicle": entity.get(), "seat": seat, "from": from}),
    )
    .map(|event| (player.get(), event))
}
