// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::resources::recordings::{ENDING_GRACE, Of, lock};
use crate::resources::tests::{Fixture, player};
use romevi_session::Order;
use romevi_session::capture::Kind;
use romevi_session::record::{Ask, End, Stop};
use romevi_session::screen::Video;
use std::time::Instant;

#[test]
fn a_recording_is_ordered_from_the_game_and_ends_when_it_says() {
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    host.players(vec![player(1), player(2)]);
    host.record((1, 40), "voicemail".into(), "hi".into(), (None, false));
    let asked = Ask {
        id: 40,
        kind: Kind::Microphone,
        video: None,
        sound: false,
    };
    assert!(host.queues[&1].contains(&Order::Record(asked)));
    host.record_started(2, 40, None);
    assert!(lock(&host.recordings).name_of(40).is_some());
    host.record_started(1, 40, None);
    assert_eq!(
        lock(&host.recordings).progress("voicemail", 40),
        Some((0, 0.0, None))
    );
    host.record_stop("voicemail", 40);
    assert!(host.queues[&1].contains(&Order::RecordStop(Stop { id: 40 })));
    host.record_ended(1, 40, End::Stopped);
    host.recordings_maintain(Instant::now() + ENDING_GRACE);
    assert!(lock(&host.recordings).name_of(40).is_none());
}

#[test]
fn a_player_not_on_the_server_or_a_refusing_game_leaves_no_file() {
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    host.players(vec![player(1)]);
    host.record((9, 41), "voicemail".into(), "away".into(), (None, false));
    assert!(lock(&host.recordings).name_of(41).is_none());
    host.record((1, 42), "voicemail".into(), "".into(), (None, false));
    let name = lock(&host.recordings).name_of(42).unwrap();
    assert!(
        name.starts_with("voice-1-") && name.ends_with(".ogg"),
        "{name}"
    );
    let why = "the player did not allow recording their microphone";
    host.record_refused(1, 42, why);
    assert!(lock(&host.recordings).name_of(42).is_none());
    assert_eq!(lock(&host.recordings).shelf().used()["voicemail"], 0);
    assert_eq!(super::refusal(Of::Voice, why), why);
    let other = super::refusal(Of::Voice, "voice off");
    assert!(other.starts_with("the player's game did not record"));
}

#[test]
fn a_resource_that_stops_ends_its_recordings_and_tells_the_game() {
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    host.players(vec![player(1)]);
    host.record((1, 43), "voicemail".into(), "long".into(), (None, false));
    host.record_started(1, 43, None);
    host.recordings_stopped("voicemail");
    host.recordings_maintain(Instant::now());
    assert!(host.queues[&1].contains(&Order::RecordStop(Stop { id: 43 })));
    // A player who leaves ends theirs too.
    host.record((1, 44), "other".into(), "b".into(), (None, false));
    host.players(vec![]);
    host.recordings_maintain(Instant::now());
    assert!(lock(&host.recordings).name_of(44).is_none());
}

#[test]
fn a_screen_recording_is_ordered_with_its_picture_at_the_owners_bitrate_at_most() {
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    host.players(vec![player(1)]);
    let asked = Video {
        width: 1280,
        fps: 30,
        kbps: 4000,
    };
    host.record((1, 50), "replays".into(), "".into(), (Some(asked), true));
    let ordered = Ask {
        id: 50,
        kind: Kind::Screen,
        video: Some(Video {
            kbps: 1500,
            ..asked
        }),
        sound: true,
    };
    assert!(host.queues[&1].contains(&Order::Record(ordered)));
    let name = lock(&host.recordings).name_of(50).unwrap();
    assert!(
        name.starts_with("screen-1-") && name.ends_with(".mp4"),
        "{name}"
    );
    // The player is recorded once in each kind: a voice recording beside it is fine.
    host.record((1, 51), "replays".into(), "talk".into(), (None, false));
    assert!(lock(&host.recordings).name_of(51).is_some());
    let why = "the player did not allow recording their game";
    host.record_refused(1, 50, why);
    assert_eq!(super::refusal(Of::Screen(asked, true), why), why);
}
