// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::entity::EntityId;
use serde_json::json;

use super::orders::Answer;
use romevi_session::order::PICKUP;

/// The pickup answer in `order`, read as the session thread reads it.
fn read(order: &Option<romevi_session::Order>) -> Option<Answer> {
    order.as_ref().and_then(super::orders::read)
}

#[test]
fn the_server_s_pickup_answers_are_read_and_nothing_else() {
    let answer = crate::world::order_from(
        PICKUP,
        json!({"entity": 1_048_577, "granted": false, "code": 13}),
    );
    assert_eq!(
        read(&answer),
        Some(Answer {
            entity: EntityId::new(1_048_577).unwrap(),
            granted: false,
            code: 13
        })
    );
    let player = crate::world::order_from(PICKUP, json!({"entity": 3, "granted": true, "code": 0}));
    assert_eq!(read(&player), None, "a player's id is not an object's");
    assert_eq!(
        read(&crate::world::order_from(
            romevi_session::order::SEAT,
            json!({"entity": 1_048_577, "seat": 0, "granted": true, "code": 0})
        )),
        None
    );
}
