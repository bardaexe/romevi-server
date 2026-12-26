// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::resources::recordings::{ENDING_GRACE, Of, lock};
use crate::resources::tests::{Fixture, player};
use romevi_session::Order;
use romevi_session::capture::Kind;
use romevi_session::record::{Ask, End, Stop};
use romevi_session::screen::Video;
use std::time::Instant;

fn words(name: &str) -> (String, String) {
    (name.to_owned(), "a message".to_owned())
}

#[test]
fn a_recording_is_ordered_from_the_game_and_ends_when_it_says() {
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    host.players(vec![player(1), player(2)]);
    host.record((1, 40), "voicemail".into(), words("hi"), None);
    let asked = Ask {
        id: 40,
        kind: Kind::Microphone,
        resource: "voicemail".into(),
        reason: "a message".into(),
        video: None,
    };
    assert!(host.queues[&1].contains(&Order::Record(asked)));
    host.record_started(2, 40);
    assert!(lock(&host.recordings).name_of(40).is_some());
    host.record_started(1, 40);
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
    host.record((9, 41), "voicemail".into(), words("away"), None);
    assert!(lock(&host.recordings).name_of(41).is_none());
    host.record((1, 42), "voicemail".into(), words(""), None);
    let name = lock(&host.recordings).name_of(42).unwrap();
    assert!(
        name.starts_with("voice-1-") && name.ends_with(".ogg"),
        "{name}"
    );
    host.record_refused(1, 42, romevi_session::capture::NOT_ALLOWED);
    assert!(lock(&host.recordings).name_of(42).is_none());
    assert_eq!(lock(&host.recordings).shelf().used("voicemail"), 0);
    assert_eq!(
        super::refusal(Of::Voice, romevi_session::capture::NOT_ALLOWED),
        "the player did not allow recording their microphone"
    );
}

#[test]
fn a_resource_that_stops_ends_its_recordings_and_tells_the_game() {
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    host.players(vec![player(1)]);
    host.record((1, 43), "voicemail".into(), words("long"), None);
    host.record_started(1, 43);
    host.recordings_stopped("voicemail");
    host.recordings_maintain(Instant::now());
    assert!(host.queues[&1].contains(&Order::RecordStop(Stop { id: 43 })));
    // A player who leaves ends theirs too.
    host.record((1, 44), "other".into(), words("b"), None);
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
    host.record((1, 50), "replays".into(), words(""), Some(asked));
    let ordered = Ask {
        id: 50,
        kind: Kind::Screen,
        resource: "replays".into(),
        reason: "a message".into(),
        video: Some(Video {
            kbps: 1500,
            ..asked
        }),
    };
    assert!(host.queues[&1].contains(&Order::Record(ordered)));
    let name = lock(&host.recordings).name_of(50).unwrap();
    assert!(
        name.starts_with("screen-1-") && name.ends_with(".mp4"),
        "{name}"
    );
    // The player is recorded once in each kind: a voice recording beside it is fine.
    host.record((1, 51), "replays".into(), words("talk"), None);
    assert!(lock(&host.recordings).name_of(51).is_some());
    host.record_refused(1, 50, romevi_session::capture::NOT_ALLOWED);
    assert_eq!(
        super::refusal(Of::Screen(asked), romevi_session::capture::NOT_ALLOWED),
        "the player did not allow recording their screen"
    );
}
