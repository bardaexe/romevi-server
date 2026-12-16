// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::json;

use super::orders::{Answer, PICKUP, read};

#[test]
fn the_server_s_pickup_answers_are_read_and_nothing_else() {
    let answer = Event::new(
        PICKUP,
        vec![json!({"entity": 1_048_577, "granted": false, "code": 13})],
    )
    .unwrap();
    assert_eq!(
        read(&answer),
        Some(Answer {
            entity: EntityId::new(1_048_577).unwrap(),
            granted: false,
            code: 13
        })
    );
    let player = Event::new(PICKUP, vec![json!({"entity": 3, "granted": true})]).unwrap();
    assert_eq!(read(&player), None, "a player's id is not an object's");
    assert_eq!(
        read(&Event::new("romevi:seat", vec![json!({})]).unwrap()),
        None
    );
}
