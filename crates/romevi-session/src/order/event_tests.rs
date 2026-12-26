// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A sample of each order about the game's street events, for the round trip every order makes
//! (`tests`). No event of an older protocol carried them: each sample's is its fields.

use super::*;
use crate::resource::Event;
use serde_json::{Value, json};

/// The orders of the other sample files put after `samples`, these last.
pub(super) fn with_all(samples: Vec<(Order, Event)>) -> Vec<(Order, Event)> {
    let mut all = super::fire_out_tests::with(super::particles_tests::with(samples));
    all.extend(self::samples());
    all
}

pub(super) fn samples() -> Vec<(Order, Event)> {
    let told = |name: &str, fields: Value| Event::new(name, vec![fields]).unwrap();
    vec![
        (
            Order::WorldEvents(WorldEvents {
                may_host: true,
                held: vec![(1_920_960_125, 1_342_418_883)],
                entities: 24,
            }),
            told(
                WORLD_EVENTS,
                json!({"mayHost": true, "held": [[1_920_960_125, 1_342_418_883]], "entities": 24}),
            ),
        ),
        (
            Order::EventAnswer(EventAnswer {
                reference: 3,
                event: Some(12),
                code: 0,
            }),
            told(
                EVENT_ANSWER,
                json!({"reference": 3, "event": 12, "code": 0}),
            ),
        ),
        (
            Order::EventEnd(EventEnd {
                event: 12,
                reason: "cancelled".into(),
            }),
            told(EVENT_END, json!({"event": 12, "reason": "cancelled"})),
        ),
        (
            Order::EventEntities(EventEntities {
                event: 12,
                accepted: vec![(1, 9)],
                refused: vec![(2, 5)],
            }),
            told(
                EVENT_ENTITIES,
                json!({"event": 12, "accepted": [[1, 9]], "refused": [[2, 5]]}),
            ),
        ),
    ]
}
