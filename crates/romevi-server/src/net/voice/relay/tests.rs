// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::world::voice::Membership;
use crate::world::voice::effects::{Pair, Scope};

/// A player at `x` metres on the x axis, in world 1.
fn at(id: u64, x: f32) -> Presence {
    Presence {
        id,
        position: [x, 0.0, 0.0],
        world: 1,
        bucket: 0,
    }
}

fn relay() -> Relay {
    Relay::new(30.0).unwrap()
}

/// Who hears `speaker`'s frame `sequence`, by id.
fn heard_by(relay: &mut Relay, speaker: u64, sequence: u32, roster: &[Presence]) -> Vec<u64> {
    let now = Instant::now();
    relay
        .route(speaker, sequence, roster, now)
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn a_muted_speaker_is_not_sent_to_that_listener() {
    let roster = [at(1, 0.0), at(2, 10.0), at(3, 5.0)];
    let mut relay = relay();
    assert!(relay.talk.set_muted(2, 1, true));
    assert_eq!(heard_by(&mut relay, 1, 1, &roster), [3]);
    // The muted speaker still hears the one who muted them.
    assert_eq!(heard_by(&mut relay, 2, 1, &roster), [1, 3]);
    assert!(relay.talk.set_muted(2, 1, false));
    assert_eq!(heard_by(&mut relay, 1, 2, &roster), [2, 3]);
}

#[test]
fn only_nearby_players_in_the_same_world_and_bucket_hear() {
    let now = Instant::now();
    let far_world = Presence {
        world: 2,
        ..at(4, 10.0)
    };
    let apart = Presence {
        bucket: 7,
        ..at(5, 5.0)
    };
    let roster = [at(1, 0.0), at(2, 10.0), at(3, 40.0), far_world, apart];
    let mut relay = relay();
    assert_eq!(
        relay.route(1, 1, &roster, now).unwrap(),
        [(
            2,
            Heard::Near {
                range: 30.0,
                at: [0.0; 3],
            }
        )]
    );
    // Not in the roster: no position.
    assert!(matches!(
        relay.route(6, 1, &roster, now),
        Err(VoiceError::Position)
    ));
    // The bucket's own players hear each other.
    let together = [at(1, 0.0), at(2, 10.0), at(5, 5.0)];
    assert_eq!(heard_by(&mut relay, 1, 2, &together), [2, 5]);
}

#[test]
fn the_radius_is_one_to_a_hundred_metres_and_inclusive_in_three_dimensions() {
    for bad in [0.5, 100.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0] {
        assert!(Relay::new(bad).is_err(), "{bad}");
    }
    let mut relay = Relay::new(1.0).unwrap();
    relay.set_radius(100.0).unwrap();
    for bad in [0.5, 100.5, f32::NAN] {
        assert!(relay.set_radius(bad).is_err(), "{bad}");
        assert_eq!(relay.radius(), 100.0);
    }
    relay.set_radius(30.0).unwrap();
    let roster = [at(1, 0.0), at(2, 30.0), at(3, -30.5)];
    assert_eq!(heard_by(&mut relay, 1, 1, &roster), [2]);
    let high = Presence {
        position: [20.0, 20.0, 20.0],
        ..at(2, 0.0)
    };
    assert!(heard_by(&mut relay, 1, 2, &[at(1, 0.0), high]).is_empty());
}

#[test]
fn a_players_range_decides_how_far_they_carry_and_goes_with_the_frame() {
    let now = Instant::now();
    let mut relay = relay();
    let roster = [at(1, 0.0), at(2, 3.0), at(3, 50.0), at(4, 400.0)];
    assert!(relay.talk.set_range("whisper", 4.0));
    assert!(relay.talk.set_range("megaphone", 500.0));
    assert!(relay.talk.set_player_range(1, Some("whisper")));
    assert_eq!(
        relay.route(1, 1, &roster, now).unwrap(),
        [(
            2,
            Heard::Near {
                range: 4.0,
                at: [0.0; 3],
            }
        )]
    );
    assert!(relay.talk.set_player_range(1, Some("megaphone")));
    assert_eq!(heard_by(&mut relay, 1, 2, &roster), [2, 3, 4]);
    // A range taken away: the server's radius again.
    assert!(relay.talk.remove_range("megaphone"));
    assert_eq!(heard_by(&mut relay, 1, 3, &roster), [2]);
    relay.set_radius(60.0).unwrap();
    assert_eq!(heard_by(&mut relay, 1, 4, &roster), [2, 3]);
}

#[test]
fn channels_reach_anywhere_in_the_world_but_near_comes_first() {
    let now = Instant::now();
    let mut relay = relay();
    let far_world = Presence {
        world: 2,
        ..at(5, 0.0)
    };
    let other_bucket = Presence {
        bucket: 3,
        ..at(6, 900.0)
    };
    let roster = [
        at(1, 0.0),
        at(2, 10.0),
        at(3, 5000.0),
        at(4, 9000.0),
        far_world,
        other_bucket,
    ];
    for id in [1, 2, 3, 5, 6] {
        assert!(relay.talk.join(id, "police", Membership::Talk));
    }
    assert!(relay.talk.join(4, "police", Membership::Listen));
    assert_eq!(
        relay.route(1, 1, &roster, now).unwrap(),
        [
            (
                2,
                Heard::Near {
                    range: 30.0,
                    at: [0.0; 3],
                }
            ),
            (3, Heard::Channel),
            (4, Heard::Channel),
            (6, Heard::Channel),
        ]
    );
    // A listener talks to no one far away; a radio member only while transmitting.
    assert_eq!(heard_by(&mut relay, 4, 1, &roster), Vec::<u64>::new());
    assert!(relay.talk.join(3, "police", Membership::Radio));
    assert!(heard_by(&mut relay, 3, 1, &roster).is_empty());
    relay.talk.set_transmitting(3, true);
    assert_eq!(heard_by(&mut relay, 3, 2, &roster), [1, 2, 4, 6]);
}

#[test]
fn replay_and_rate_are_bounded_and_a_new_world_or_bucket_starts_afresh() {
    let now = Instant::now();
    let roster = [at(1, 0.0), at(2, 10.0)];
    let mut relay = relay();
    for sequence in 1..=30 {
        relay.route(1, sequence, &roster, now).unwrap();
    }
    assert!(matches!(
        relay.route(1, 31, &roster, now),
        Err(VoiceError::Rate)
    ));
    let later = now + Duration::from_secs(1);
    assert!(matches!(
        relay.route(1, 30, &roster, later),
        Err(VoiceError::Sequence)
    ));
    assert!(relay.route(1, 31, &roster, later).is_ok());
    // Serial order: the wrap from the top to 1 is newer.
    let mut wrap = Relay::new(30.0).unwrap();
    wrap.route(1, u32::MAX, &roster, now).unwrap();
    assert!(wrap.route(1, 1, &roster, now).is_ok());

    let moved = |bucket| {
        [
            Presence {
                bucket,
                ..at(1, 0.0)
            },
            Presence {
                bucket,
                ..at(2, 10.0)
            },
        ]
    };
    assert!(relay.route(1, 5, &moved(3), later).is_ok());
    assert!(matches!(
        relay.route(1, 5, &moved(3), later),
        Err(VoiceError::Sequence)
    ));
    // A speaker who left is forgotten, looked for once for each change: their next frame may
    // start anywhere.
    relay.keep(1, |id| id == 2);
    assert!(relay.route(1, 2, &moved(3), later).is_ok());
    relay.keep(1, |_| panic!("nothing changed since"));
    // One whose game came back on a new connection counts from the start again, once.
    relay.follow(1, 10);
    assert!(relay.route(1, 7, &moved(3), later).is_ok());
    relay.follow(1, 10);
    assert!(relay.route(1, 1, &moved(3), later).is_err());
    relay.follow(1, 11);
    assert!(relay.route(1, 1, &moved(3), later).is_ok());
}

#[test]
fn the_roster_is_bounded() {
    let now = Instant::now();
    let roster = [
        at(0, 0.0),
        at(1, 0.0),
        at(2, 100_000.5),
        Presence {
            position: [0.0, f32::NAN, 0.0],
            ..at(3, 0.0)
        },
        at(4, -100_000.0),
    ];
    let mut relay = relay();
    for id in [0, 2, 3] {
        assert!(
            matches!(relay.route(id, 1, &roster, now), Err(VoiceError::Position)),
            "{id}"
        );
    }
    assert!(relay.route(1, 1, &roster, now).is_ok());
    assert!(relay.route(4, 1, &roster, now).is_ok());
    // Every player a server can seat is followed, and no more.
    let ceiling = romevi_session::PLAYER_CEILING as u64;
    let crowd: Vec<Presence> = (1..=ceiling + 1).map(|id| at(id, 0.0)).collect();
    assert_eq!(
        heard_by(&mut relay, ceiling, 1, &crowd).len(),
        romevi_session::PLAYER_CEILING - 1
    );
    assert!(matches!(
        relay.route(ceiling + 1, 1, &crowd, now),
        Err(VoiceError::Position)
    ));
}

#[test]
fn a_channel_frame_carries_the_channel_s_volume_and_a_near_one_the_pair_s() {
    let roster = [at(1, 0.0), at(2, 10.0), at(3, 900.0)];
    let mut relay = relay();
    relay.talk.join(1, "police", Membership::Talk);
    relay.talk.join(2, "police", Membership::Listen);
    relay.talk.join(3, "police", Membership::Listen);
    assert!(relay.talk.set_volume(2, 1, 50));
    assert!(relay.talk.set_volume(3, 1, 50));
    assert!(relay.talk.set_channel_volume(2, "police", 30));
    assert!(relay.talk.set_channel_volume(3, "police", 30));
    let heard = relay.route(1, 1, &roster, Instant::now()).unwrap();
    let volumes: Vec<(u64, u8)> = heard
        .iter()
        .map(|(id, how)| (*id, relay.volume(*id, 1, how)))
        .collect();
    // Near: the pair's 50 alone. On the channel: 50 x 30 / 100.
    assert_eq!(volumes, [(2, 50), (3, 15)]);
}

#[test]
fn each_listener_s_frame_names_the_effect_they_hear_it_through() {
    use romevi_session::voice_effect::VoiceEffect;
    let roster = [at(1, 0.0), at(2, 10.0), at(3, 900.0)];
    let mut relay = relay();
    for id in [1, 2, 3] {
        assert!(relay.talk.join(id, "police", Membership::Talk));
        assert!(relay.talk.join(id, "taxi", Membership::Talk));
    }
    let mut sequence = 0;
    let mut effects = |relay: &mut Relay| -> Vec<(u64, u8)> {
        sequence += 1;
        let heard = relay.route(1, sequence, &roster, Instant::now()).unwrap();
        let through = |(id, how): &(u64, Heard)| (*id, relay.effect(*id, 1, how));
        heard.iter().map(through).collect()
    };
    assert_eq!(effects(&mut relay), [(2, 0), (3, 0)]);

    for name in ["radio", "phone", "mask", "dull"] {
        let table = &mut relay.talk.effects;
        table.define(name, VoiceEffect::neutral(0)).unwrap();
    }
    let table = &mut relay.talk.effects;
    table.set_channel("police", Some("radio")).unwrap();
    table.set_channel("taxi", Some("phone")).unwrap();
    table.set_speaker(1, Some("mask")).unwrap();
    // As loud as each other: the first channel by name counts.
    assert_eq!(effects(&mut relay), [(2, 3), (3, 1)]);
    // The loudest channel counts, for the volume and the effect alike.
    assert!(relay.talk.set_channel_volume(3, "taxi", 150));
    assert_eq!(effects(&mut relay), [(2, 3), (3, 2)]);
    let table = &mut relay.talk.effects;
    table.set_listener(3, Some(("dull", Scope::All))).unwrap();
    table.set_pair(2, 1, Some(Pair::Plain)).unwrap();
    assert_eq!(effects(&mut relay), [(2, 0), (3, 4)]);
}
