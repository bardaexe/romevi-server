// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The captures' orders' samples for the orders' tests: `photo` (new in protocol 27, its camera in
//! 43), `record` and `recordStop` (new in protocol 42). No event carried them before; each sample's
//! event is its fields.
use super::*;
use crate::resource::Event;
use serde_json::json;

fn old(name: &str, args: Vec<serde_json::Value>) -> Event {
    Event::new(name, args).unwrap()
}

pub(super) fn photo() -> (Order, Event) {
    let ask = crate::photo::Ask {
        id: 7,
        width: 640,
        camera: None,
    };
    (
        Order::Photo(ask),
        old(PHOTO, vec![json!({"id": 7u64, "width": 640u32})]),
    )
}

pub(super) fn record() -> (Order, Event) {
    let ask = crate::record::Ask::sample();
    (Order::Record(ask), old(RECORD, vec![json!(ask)]))
}

pub(super) fn record_stop() -> (Order, Event) {
    let stop = crate::record::Stop { id: 4 };
    (
        Order::RecordStop(stop),
        old(RECORD_STOP, vec![json!({"id": 4u64})]),
    )
}
