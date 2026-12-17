// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! For tests: the server's orders a game heard, each as its name and its fields (an
//! [`Event`] whose one argument is the order's fields), so a test reads `name` and `args[0]`.

use romevi_session::Order;
use romevi_session::packet::{self, ToClient};
use romevi_session::resource::Event;

/// `order` as its name and its fields.
pub(crate) fn as_event(order: &Order) -> Event {
    let mut fields = serde_json::to_value(order).expect("an order is JSON");
    if let Some(fields) = fields.as_object_mut() {
        fields.remove("order");
    }
    Event {
        name: order.name().to_owned(),
        args: vec![fields],
    }
}

/// The orders among `packets`, in order.
pub(crate) fn orders(packets: Vec<ToClient>) -> Vec<Event> {
    packets
        .into_iter()
        .filter_map(|packet| match packet {
            ToClient::Order(order) => Some(as_event(&order)),
            _ => None,
        })
        .collect()
}

/// The orders among the packets of `bytes` (one a line, as a push frame carries them).
pub(crate) fn orders_in(bytes: &[u8]) -> Vec<Event> {
    let packets = packet::lines(bytes)
        .map(|line| ToClient::decode(line).expect("a packet"))
        .collect();
    orders(packets)
}
