// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_voice::packet::parse_reply;

fn player(id: u64, x: f32, world: u64) -> Presence {
    Presence {
        id,
        position: [x, 0.0, 0.0],
        world,
        bucket: 0,
    }
}

#[test]
fn voices_carry_only_within_a_routing_bucket() {
    let mut relay = Relay::new(30.0).unwrap();
    let instanced = Presence {
        bucket: 7,
        ..player(3, 5.0, 1)
    };
    relay.update(&[player(1, 0.0, 1), player(2, 10.0, 1), instanced]);
    let now = Instant::now();
    relay.answer(1, "VOICE 1 AQ==", now).unwrap();
    assert_eq!(
        parse_reply(&relay.answer(2, "VOICES", now).unwrap()).unwrap()[0].speaker,
        1
    );
    // Standing between them, in another bucket: they hear nothing, and are not heard.
    assert_eq!(relay.answer(3, "VOICES", now).unwrap(), "VOICES 0");
    relay.answer(3, "VOICE 1 AQ==", now).unwrap();
    assert_eq!(relay.answer(1, "VOICES", now).unwrap(), "VOICES 0");
    // Back in bucket 0, the next words reach them.
    relay.update(&[player(1, 0.0, 1), player(2, 10.0, 1), player(3, 5.0, 1)]);
    relay.answer(1, "VOICE 2 AQ==", now).unwrap();
    assert_eq!(
        parse_reply(&relay.answer(3, "VOICES", now).unwrap()).unwrap()[0].speaker,
        1
    );
}

#[test]
fn routes_only_to_nearby_authenticated_players_in_same_world() {
    let mut relay = Relay::new(30.0).unwrap();
    relay.update(&[
        player(1, 0.0, 1),
        player(2, 10.0, 1),
        player(3, 40.0, 1),
        player(4, 10.0, 2),
    ]);
    let now = Instant::now();
    relay.answer(1, "VOICE 1 AQ==", now).unwrap();
    assert_eq!(
        parse_reply(&relay.answer(2, "VOICES", now).unwrap()).unwrap()[0].speaker,
        1
    );
    assert_eq!(relay.answer(3, "VOICES", now).unwrap(), "VOICES 0");
    assert_eq!(relay.answer(4, "VOICES", now).unwrap(), "VOICES 0");
    assert!(matches!(
        relay.answer(5, "VOICE 2 AQ==", now),
        Err(VoiceError::Position)
    ));
}

#[test]
fn moving_out_of_range_drops_queued_audio_and_old_packets_expire() {
    let mut relay = Relay::new(30.0).unwrap();
    relay.update(&[player(1, 0.0, 1), player(2, 10.0, 1)]);
    let now = Instant::now();
    relay.answer(1, "VOICE 1 AQ==", now).unwrap();
    relay.update(&[player(1, 0.0, 1), player(2, 100.0, 1)]);
    assert_eq!(relay.answer(2, "VOICES", now).unwrap(), "VOICES 0");
    relay.update(&[player(1, 0.0, 1), player(2, 10.0, 1)]);
    relay.answer(1, "VOICE 2 AQ==", now).unwrap();
    assert_eq!(
        relay
            .answer(2, "VOICES", now + Duration::from_secs(1))
            .unwrap(),
        "VOICES 0"
    );
}

#[test]
fn rejects_replay_and_bounds_rate_and_queue() {
    let mut relay = Relay::new(30.0).unwrap();
    relay.update(&[player(1, 0.0, 1), player(2, 10.0, 1)]);
    let now = Instant::now();
    for n in 0..30 {
        relay.answer(1, &format!("VOICE {n} AQ=="), now).unwrap();
    }
    assert!(matches!(
        relay.answer(1, "VOICE 30 AQ==", now),
        Err(VoiceError::Rate)
    ));
    assert_eq!(relay.states[&2].queue.len(), 12);
    assert!(matches!(
        relay.answer(1, "VOICE 29 AQ==", now + Duration::from_secs(1)),
        Err(VoiceError::Sequence)
    ));
}
