// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

fn presence(id: u64, position: [f32; 3], bucket: u32) -> Presence {
    Presence {
        id,
        position,
        world: 1,
        bucket,
    }
}

fn players(list: &[u64]) -> Audience {
    Audience::Players(list.to_vec())
}

/// At `volume`, through no effect.
fn loud(volume: u8) -> Shape {
    Shape {
        volume,
        ..Shape::default()
    }
}

#[test]
fn a_playback_owes_a_frame_every_forty_milliseconds_and_skips_when_far_behind() {
    let start = Instant::now();
    let mut playbacks = Playbacks::default();
    let id = playbacks
        .add("voicemail", players(&[1]), loud(100), start)
        .unwrap();
    assert_eq!(
        playbacks.due(start),
        [Owed {
            id,
            skip: 0,
            send: 1
        }]
    );
    assert!(playbacks.due(start).is_empty(), "not again at once");
    assert_eq!(playbacks.next_due(), Some(start + FRAME));
    assert_eq!(
        playbacks.due(start + FRAME * 2),
        [Owed {
            id,
            skip: 0,
            send: 2
        }]
    );
    // Far behind: at most CATCH_UP now, the rest skipped.
    let late = playbacks.due(start + FRAME * 12);
    assert_eq!(
        late,
        [Owed {
            id,
            skip: 7,
            send: CATCH_UP
        }]
    );
    assert!(playbacks.stop("voicemail", id));
    assert!(!playbacks.playing(id));
}

#[test]
fn listed_players_hear_it_anywhere_and_a_placed_one_only_near_in_its_bucket() {
    let start = Instant::now();
    let mut playbacks = Playbacks::default();
    let listed = playbacks
        .add("voicemail", players(&[2]), loud(100), start)
        .unwrap();
    let near = Audience::Near {
        at: [0.0, 0.0, 0.0],
        range: 10.0,
        bucket: 0,
    };
    let placed = playbacks.add("voicemail", near, loud(100), start).unwrap();
    let roster = [
        presence(1, [5.0, 0.0, 0.0], 0),
        presence(2, [500.0, 0.0, 0.0], 0),
        presence(3, [1.0, 0.0, 0.0], 7),
    ];
    let routed = playbacks.listeners(&[listed, placed], &roster);
    assert_eq!(routed[&listed], [(2, Heard::Channel)]);
    assert_eq!(
        routed[&placed],
        [(
            1,
            Heard::Near {
                range: 10.0,
                at: [0.0, 0.0, 0.0]
            }
        )],
        "not the far one, not the one in another bucket"
    );
}

#[test]
fn a_listener_hears_a_few_playbacks_and_the_server_plays_a_few() {
    let start = Instant::now();
    let mut playbacks = Playbacks::default();
    let ids: Vec<u64> = (0..MOST_PLAYBACKS)
        .map(|_| playbacks.add("a", players(&[1]), loud(100), start).unwrap())
        .collect();
    assert_eq!(
        playbacks.add("a", players(&[1]), loud(100), start),
        Err(BUSY)
    );
    let routed = playbacks.listeners(&ids, &[presence(1, [0.0; 3], 0)]);
    let heard = routed.values().filter(|list| !list.is_empty()).count();
    assert_eq!(heard, MOST_PER_LISTENER);
    assert_eq!(playbacks.resource_stopped("a").len(), MOST_PLAYBACKS);
}

#[test]
fn a_bad_place_and_the_speakers_number_are_kept_in_bounds() {
    let mut playbacks = Playbacks::default();
    let far = Audience::Near {
        at: [0.0; 3],
        range: 1000.0,
        bucket: 0,
    };
    assert_eq!(
        playbacks.add("a", far, loud(100), Instant::now()),
        Err(BAD_PLACE)
    );
    assert!(speaker_of(1) > romevi_session::PLAYER_CEILING as u64);
    assert!(speaker_of(1) >= PLAYBACK_SPEAKER_BASE);
}
