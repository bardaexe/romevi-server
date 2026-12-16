// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_voice::packet::parse_reply;

/// A player at `x` metres on the x axis, in world 1.
fn at(id: u64, x: f32) -> Presence {
    Presence {
        id,
        position: [x, 0.0, 0.0],
        world: 1,
        bucket: 0,
    }
}

fn relay(roster: &[Presence]) -> Relay {
    let mut relay = Relay::new(30.0).unwrap();
    relay.update(roster);
    relay
}

/// `VOICE <sequence> <data>` with a small packet of its own.
fn voice(sequence: u32) -> String {
    Packet::new(sequence, vec![1, 2, 3, sequence as u8])
        .unwrap()
        .request()
}

/// What a poll hands `id`.
fn heard(relay: &mut Relay, id: u64, now: Instant) -> Vec<Received> {
    parse_reply(&relay.answer(id, "VOICES", now).unwrap()).unwrap()
}

#[test]
fn only_nearby_players_in_the_same_world_hear() {
    let now = Instant::now();
    let far_world = Presence {
        world: 2,
        ..at(4, 10.0)
    };
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0), at(3, 40.0), far_world]);
    assert_eq!(relay.answer(1, &voice(0), now).unwrap(), "VOICES 0");
    let got = heard(&mut relay, 2, now);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].speaker, 1);
    assert_eq!(got[0].packet.sequence(), 0);
    assert_eq!(relay.answer(3, "VOICES", now).unwrap(), "VOICES 0");
    assert_eq!(relay.answer(4, "VOICES", now).unwrap(), "VOICES 0");
    // The speaker does not hear itself.
    assert_eq!(relay.answer(1, "VOICES", now).unwrap(), "VOICES 0");
    // Not in the roster: no position, whatever the line.
    assert!(matches!(
        relay.answer(5, "VOICES", now),
        Err(VoiceError::Position)
    ));
    assert!(matches!(
        relay.answer(5, "nonsense", now),
        Err(VoiceError::Position)
    ));
}

#[test]
fn voices_stay_within_a_routing_bucket() {
    let now = Instant::now();
    let apart = Presence {
        bucket: 7,
        ..at(3, 5.0)
    };
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0), apart]);
    relay.answer(1, &voice(0), now).unwrap();
    assert_eq!(heard(&mut relay, 2, now)[0].speaker, 1);
    assert_eq!(relay.answer(3, "VOICES", now).unwrap(), "VOICES 0");
    relay.answer(3, &voice(0), now).unwrap();
    assert_eq!(relay.answer(1, "VOICES", now).unwrap(), "VOICES 0");

    relay.update(&[at(1, 0.0), at(2, 10.0), at(3, 5.0)]);
    relay.answer(1, &voice(1), now).unwrap();
    let got = heard(&mut relay, 3, now);
    assert_eq!((got.len(), got[0].speaker), (1, 1));
}

#[test]
fn moving_out_of_range_drops_queued_audio_and_old_packets_expire() {
    let now = Instant::now();
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0)]);
    relay.answer(1, &voice(1), now).unwrap();
    relay.update(&[at(1, 0.0), at(2, 100.0)]);
    assert_eq!(relay.answer(2, "VOICES", now).unwrap(), "VOICES 0");
    relay.update(&[at(1, 0.0), at(2, 10.0)]);
    relay.answer(1, &voice(2), now).unwrap();
    let later = now + Duration::from_secs(1);
    assert_eq!(relay.answer(2, "VOICES", later).unwrap(), "VOICES 0");

    // A speaker who leaves takes what it said with it.
    relay.answer(1, &voice(3), later).unwrap();
    relay.update(&[at(2, 10.0)]);
    assert_eq!(relay.answer(2, "VOICES", later).unwrap(), "VOICES 0");
}

#[test]
fn replay_rate_and_queue_are_bounded() {
    let now = Instant::now();
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0)]);
    for sequence in 0..30 {
        relay.answer(1, &voice(sequence), now).unwrap();
    }
    assert!(matches!(
        relay.answer(1, &voice(30), now),
        Err(VoiceError::Rate)
    ));
    // Rate before replay: an old sequence over the rate is still a rate refusal.
    assert!(matches!(
        relay.answer(1, &voice(3), now),
        Err(VoiceError::Rate)
    ));
    // Only the last twelve wait.
    let mut sequences = Vec::new();
    for _ in 0..3 {
        let got = heard(&mut relay, 2, now);
        assert_eq!(got.len(), 4);
        sequences.extend(got.iter().map(|r| r.packet.sequence()));
    }
    assert_eq!(sequences, (18..30).collect::<Vec<_>>());
    assert_eq!(relay.answer(2, "VOICES", now).unwrap(), "VOICES 0");

    let later = now + Duration::from_secs(1);
    assert!(matches!(
        relay.answer(1, &voice(29), later),
        Err(VoiceError::Sequence)
    ));
    assert!(relay.answer(1, &voice(30), later).is_ok());
    // Serial order: the wrap from the top to 0 is newer.
    let mut wrap = Relay::new(30.0).unwrap();
    wrap.update(&[at(1, 0.0), at(2, 10.0)]);
    wrap.answer(1, &voice(u32::MAX), now).unwrap();
    wrap.answer(1, &voice(0), now).unwrap();
    assert_eq!(heard(&mut wrap, 2, now).len(), 2);
}

#[test]
fn four_per_reply_oldest_first() {
    let now = Instant::now();
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0)]);
    for sequence in 0..6 {
        relay.answer(1, &voice(sequence), now).unwrap();
    }
    let first: Vec<u32> = heard(&mut relay, 2, now)
        .iter()
        .map(|r| r.packet.sequence())
        .collect();
    assert_eq!(first, [0, 1, 2, 3]);
    let rest: Vec<u32> = heard(&mut relay, 2, now)
        .iter()
        .map(|r| r.packet.sequence())
        .collect();
    assert_eq!(rest, [4, 5]);
}

#[test]
fn a_packet_is_fresh_for_exactly_half_a_second() {
    let now = Instant::now();
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0)]);
    relay.answer(1, &voice(0), now).unwrap();
    assert_eq!(
        heard(&mut relay, 2, now + Duration::from_millis(500)).len(),
        1
    );
    relay.answer(1, &voice(1), now).unwrap();
    assert!(heard(&mut relay, 2, now + Duration::from_millis(501)).is_empty());
}

#[test]
fn a_new_world_or_bucket_starts_afresh() {
    let now = Instant::now();
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0)]);
    relay.answer(1, &voice(10), now).unwrap();
    assert!(matches!(
        relay.answer(1, &voice(5), now),
        Err(VoiceError::Sequence)
    ));
    let moved = |world, bucket| {
        [
            Presence {
                world,
                bucket,
                ..at(1, 0.0)
            },
            Presence {
                world,
                bucket,
                ..at(2, 10.0)
            },
        ]
    };
    relay.update(&moved(2, 0));
    relay.answer(1, &voice(5), now).unwrap();
    relay.update(&moved(2, 3));
    relay.answer(1, &voice(1), now).unwrap();
    // Moving within the same world and bucket keeps the speaker's state.
    relay.update(&moved(2, 3).map(|p| Presence {
        position: [p.position[0] + 1.0, 0.0, 0.0],
        ..p
    }));
    assert!(matches!(
        relay.answer(1, &voice(1), now),
        Err(VoiceError::Sequence)
    ));
}

#[test]
fn the_radius_is_one_to_a_hundred_metres_and_inclusive() {
    for bad in [0.5, 100.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0] {
        assert!(Relay::new(bad).is_err(), "{bad}");
    }
    let mut relay = Relay::new(1.0).unwrap();
    assert_eq!(relay.radius(), 1.0);
    relay.set_radius(100.0).unwrap();
    assert_eq!(relay.radius(), 100.0);
    for bad in [0.5, 100.5, f32::NAN, f32::INFINITY] {
        assert!(relay.set_radius(bad).is_err(), "{bad}");
        assert_eq!(relay.radius(), 100.0);
    }

    let now = Instant::now();
    let mut relay = relay_at(30.0, &[at(1, 0.0), at(2, 30.0), at(3, -30.5)]);
    relay.answer(1, &voice(0), now).unwrap();
    assert_eq!(heard(&mut relay, 2, now).len(), 1);
    assert!(heard(&mut relay, 3, now).is_empty());
    // Distance counts in three dimensions.
    let mut relay = relay_at(
        30.0,
        &[
            at(1, 0.0),
            Presence {
                position: [20.0, 20.0, 20.0],
                ..at(2, 0.0)
            },
        ],
    );
    relay.answer(1, &voice(0), now).unwrap();
    assert!(heard(&mut relay, 2, now).is_empty());
}

fn relay_at(radius: f32, roster: &[Presence]) -> Relay {
    let mut relay = Relay::new(radius).unwrap();
    relay.update(roster);
    relay
}

#[test]
fn malformed_requests_take_nothing() {
    let now = Instant::now();
    let mut relay = relay(&[at(1, 0.0), at(2, 10.0)]);
    relay.answer(1, &voice(0), now).unwrap();
    let long = format!("VOICES{}", " ".repeat(2048));
    for line in [
        long.as_str(),
        "VOICE 1",
        "VOICE 1 AQID AQID",
        "VOICES x",
        "HELLO",
        "",
        "VOICE x AQID",
        "VOICE 1 ****",
    ] {
        assert!(
            matches!(relay.answer(2, line, now), Err(VoiceError::Frame)),
            "{line:?}"
        );
    }
    assert_eq!(heard(&mut relay, 2, now).len(), 1);
}

#[test]
fn the_roster_is_bounded() {
    let now = Instant::now();
    let mut relay = relay(&[
        at(0, 0.0),
        at(1, 0.0),
        at(2, 100_000.5),
        Presence {
            position: [0.0, f32::NAN, 0.0],
            ..at(3, 0.0)
        },
        at(4, -100_000.0),
    ]);
    for id in [0, 2, 3] {
        assert!(
            matches!(relay.answer(id, "VOICES", now), Err(VoiceError::Position)),
            "{id}"
        );
    }
    assert!(relay.answer(1, "VOICES", now).is_ok());
    assert!(relay.answer(4, "VOICES", now).is_ok());

    // Only the first 64 players are followed.
    let crowd: Vec<Presence> = (1..=65).map(|id| at(id, 0.0)).collect();
    relay.update(&crowd);
    assert!(relay.answer(64, "VOICES", now).is_ok());
    assert!(matches!(
        relay.answer(65, "VOICES", now),
        Err(VoiceError::Position)
    ));
}
