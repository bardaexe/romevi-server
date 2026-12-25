// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The captures' orders' samples for the orders' tests: `photo` (new in protocol 27), `record`
//! and `recordStop` (new in protocol 43). No event carried them before; each sample's event is
//! its fields.
use super::*;
use crate::resource::Event;
use serde_json::json;

fn old(name: &str, args: Vec<serde_json::Value>) -> Event {
    Event::new(name, args).unwrap()
}

pub(super) fn photo() -> (Order, Event) {
    let ask = crate::photo::Ask::sample();
    (Order::Photo(ask.clone()), old(PHOTO, vec![json!(ask)]))
}

pub(super) fn record() -> (Order, Event) {
    let ask = crate::record::Ask::sample();
    (Order::Record(ask.clone()), old(RECORD, vec![json!(ask)]))
}

pub(super) fn record_stop() -> (Order, Event) {
    let stop = crate::record::Stop { id: 4 };
    (
        Order::RecordStop(stop),
        old(RECORD_STOP, vec![json!({"id": 4u64})]),
    )
}
