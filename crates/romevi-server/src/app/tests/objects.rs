// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{ObjectDetail, Role, object_flag};

use crate::world::decisions::Decisions;
use crate::world::entities::{Happening, Refusal};
use crate::world::objects::{MAX_RESPAWN, answer};
use crate::{Server, ServerOptions};

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

#[test]
fn a_taken_pickup_is_hidden_then_comes_back_after_its_time() {
    let server = server();
    let shared = &server.shared;
    let detail = ObjectDetail::new(Role::Pickup, object_flag::FROZEN);
    let pickup = shared
        .create_object(
            "test",
            1,
            ([0.0; 3], 0.0),
            detail,
            Some(Duration::from_secs(30)),
        )
        .unwrap();
    // A respawn past a day, or an unknown flag, is refused.
    assert!(
        shared
            .create_object("test", 1, ([0.0; 3], 0.0), detail, Some(MAX_RESPAWN * 2))
            .is_err()
    );
    let now = Instant::now();
    let mut lobby = shared.lobby.lock().unwrap();
    let mut decisions = Decisions::default();
    lobby.taken(PlayerId::new(1), pickup, now, &mut decisions);
    assert_eq!(decisions.resources.len(), 1, "resources hear who took it");
    let hidden = |lobby: &crate::app::Lobby| {
        lobby
            .entities
            .get(pickup)
            .and_then(|e| e.object())
            .is_some_and(|o| o.flags & object_flag::HIDDEN != 0)
    };
    assert!(hidden(&lobby));
    // Hidden, it cannot be taken again.
    assert_eq!(
        lobby.may_take(PlayerId::new(2), pickup, Some([0.0; 3])),
        Err(Refusal::Taken)
    );
    let early = lobby
        .entities
        .maintain(now + Duration::from_secs(10), &[], None);
    assert!(early.is_empty() && hidden(&lobby));
    let back = lobby
        .entities
        .maintain(now + Duration::from_secs(31), &[], None);
    assert!(matches!(back.as_slice(), [Happening::Respawned { entity }] if *entity == pickup));
    assert!(!hidden(&lobby));
}

#[test]
fn the_answer_to_a_claim_says_granted_or_why_not() {
    let id = romevi_session::entity::EntityId::new(1 << 20).unwrap();
    let romevi_session::Order::Pickup(granted) = answer(id, None) else {
        panic!("a pickup's answer");
    };
    assert!(granted.granted);
    assert_eq!(granted.code, 0);
    let romevi_session::Order::Pickup(refused) = answer(id, Some(Refusal::TooFar)) else {
        panic!("a pickup's answer");
    };
    assert!(!refused.granted);
    assert_eq!(refused.code, Refusal::TooFar as u32);
}
