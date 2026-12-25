// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use romevi_link::quic::Trust;

use crate::platform::launcher;
use crate::platform::session::Session;

use super::inbox::{Line, ViewLog, changed_bucket, delays_line};
use super::play::{CALLBACK_LOOK, look};
use super::seat::{Entry, first_answer, not_joined_again};
use super::thread::{FAILED, UPDATE_LAUNCHER, goodbye, resolve, trust};

#[test]
fn the_server_hears_whether_the_player_left_or_the_game_failed() {
    use romevi_link::Goodbye;
    assert_eq!(goodbye(&Ok(()), false, false), Goodbye::Left);
    assert_eq!(goodbye(&Ok(()), true, false), Goodbye::OtherServer);
    let failed = Err("no way on".into());
    assert_eq!(goodbye(&failed, false, false), Goodbye::Failed);
    // Without its launcher the game cannot stay, whatever it was doing.
    assert_eq!(goodbye(&Ok(()), true, true), Goodbye::LauncherGone);
    let lost = Err(launcher::REQUIRED.to_string());
    assert_eq!(goodbye(&lost, false, true), Goodbye::LauncherGone);
}

#[test]
fn the_game_trusts_the_key_the_launcher_gave_and_without_one_only_this_pc() {
    let far: SocketAddr = "203.0.113.5:46060".parse().unwrap();
    let near: SocketAddr = "127.0.0.1:46060".parse().unwrap();
    let key = "ab".repeat(32);
    assert_eq!(trust(far, Some(&key)), Ok(Trust::Key(key.parse().unwrap())));
    assert_eq!(
        trust(near, Some(&key.to_uppercase())),
        Ok(Trust::Key(key.parse().unwrap()))
    );
    // No key (an older launcher): only a server on this PC.
    assert_eq!(trust(near, None), Ok(Trust::Loopback));
    assert_eq!(
        trust("[::1]:46060".parse().unwrap(), None),
        Ok(Trust::Loopback)
    );
    assert_eq!(trust(far, None), Err(UPDATE_LAUNCHER.to_string()));
    // A key that is not one: never connected.
    assert_eq!(trust(far, Some("abc")), Err(UPDATE_LAUNCHER.to_string()));
    assert_eq!(
        trust(near, Some(&"zz".repeat(32))),
        Err(UPDATE_LAUNCHER.to_string())
    );
}

#[test]
fn a_join_again_the_portal_cannot_serve_waits_and_says_which_connection_is_down() {
    use crate::net::reconnect::Unreachable;
    let portal = |offline| {
        not_joined_again(launcher::Error::Portal {
            words: "The ROME VI portal cannot be reached.".into(),
            offline,
        })
    };
    assert!(matches!(portal(false), Entry::Kept(Unreachable::Portal)));
    assert!(matches!(portal(true), Entry::Kept(Unreachable::Offline)));
    for error in [
        launcher::Error::Refused("the server is full".into()),
        launcher::Error::Protocol,
    ] {
        assert!(matches!(
            not_joined_again(error),
            Entry::Session(romevi_session::Error::Io(_))
        ));
    }
}

#[test]
fn a_first_join_asks_a_silent_server_again_until_its_time_is_over() {
    use crate::net::reconnect::{WINDOW, Window};
    let silent = || launcher::Error::Silent("The server did not answer in time.".into());
    let joined =
        || serde_json::from_value::<launcher::Joined>(serde_json::json!({"name": "Ana"})).unwrap();
    let now = Instant::now();

    let mut asked = 0;
    let late = first_answer(
        Window::new(now),
        || {
            asked += 1;
            if asked < 4 {
                Err(silent())
            } else {
                Ok(joined())
            }
        },
        |_| true,
    );
    assert_eq!((late.unwrap().name.as_str(), asked), ("Ana", 4));

    // The time is over: the launcher's words, without another wait.
    let over = first_answer(
        Window::new(now.checked_sub(WINDOW).unwrap()),
        || Err(silent()),
        |_| unreachable!(),
    );
    assert_eq!(over.err().unwrap(), "The server did not answer in time.");

    // The player left meanwhile.
    let left = first_answer(Window::new(now), || Err(silent()), |_| false);
    assert!(left.is_err());

    // What asking again would not change ends at once.
    let full = first_answer(
        Window::new(now),
        || Err(launcher::Error::Refused("the server is full".into())),
        |_| unreachable!(),
    );
    assert_eq!(full.err().unwrap(), "the server is full");
}

#[test]
fn resolves_only_host_and_port() {
    assert_eq!(
        resolve("127.0.0.1:4000"),
        Some("127.0.0.1:4000".parse().unwrap())
    );
    assert_eq!(resolve("[::1]:4000"), Some("[::1]:4000".parse().unwrap()));
    assert_eq!(resolve("127.0.0.1"), None);
    assert_eq!(resolve("127.0.0.1:0"), None);
}

#[test]
fn a_routing_bucket_change_is_noticed() {
    let world = |bucket: u32| {
        romevi_session::shared_world::Environment::parse(&serde_json::json!({
            "schema": 2, "id": "a".repeat(32), "seconds": 10, "weather": 0,
            "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true,
            "bucket": bucket
        }))
        .unwrap()
    };
    assert_eq!(changed_bucket(Some(&world(0)), Some(&world(4))), Some(4));
    assert_eq!(changed_bucket(Some(&world(4)), Some(&world(0))), Some(0));
    assert_eq!(changed_bucket(Some(&world(4)), Some(&world(4))), None);
    // The first reading, and another server's world, are no change of bucket.
    assert_eq!(changed_bucket(None, Some(&world(4))), None);
    let other = romevi_session::shared_world::Environment {
        id: "b".repeat(32),
        ..world(4)
    };
    assert_eq!(changed_bucket(Some(&world(0)), Some(&other)), None);
}

#[test]
fn the_views_are_counted_once_a_minute_and_unreadable_ones_warned_of() {
    let start = Instant::now();
    let second = |n: u64| start + Duration::from_secs(n);
    let mut views = ViewLog::default();
    assert!(views.turn(start, 1, 0, Some((1, 3))).is_empty());
    assert!(views.turn(second(30), 2, 1, Some((2, 4))).is_empty());
    assert_eq!(
        views.turn(second(60), 1, 1, None),
        [Line::Info(
            "views: 4 taken in the last minute, 1 could not be read; 2 players and 4 entities listed"
                .to_owned()
        )]
    );
    // Counted again from there.
    assert!(views.turn(second(61), 0, 1, None).is_empty());
    // Many in a row unread: warned once, and told when they read again.
    assert!(views.turn(second(62), 0, 21, None).is_empty());
    let warned = views.turn(second(63), 0, 42, None);
    assert_eq!(
        warned,
        [Line::Warn(
            "the server's views cannot be read (41 in a row): other players stand still".to_owned()
        )]
    );
    assert!(views.turn(second(64), 0, 50, None).is_empty());
    assert_eq!(
        views.turn(second(65), 1, 50, Some((1, 0))),
        [Line::Info(
            "the server's views can be read again".to_owned()
        )]
    );
    // A new connection counts from 0 again.
    assert!(views.turn(second(66), 1, 2, None).is_empty());
    assert_eq!(
        views.turn(second(121), 0, 2, None),
        [Line::Info(
            "views: 2 taken in the last minute, 51 could not be read; 1 players and 0 entities listed"
                .to_owned()
        )]
    );
}

#[test]
fn offline_without_the_launcher() {
    // No ROMEVI_LAUNCHER_PIPE in the test environment.
    let session = Session::default();
    assert_eq!(session.run(), Err(launcher::REQUIRED.to_string()));
}

#[test]
fn the_playback_line_says_how_late_each_player_is_and_why() {
    use romevi_session::PlayerId;
    use romevi_session::remote::Arrivals;
    assert_eq!(delays_line(&[]), None);
    assert_eq!(
        delays_line(&[(PlayerId::new(2), 60.0, None)]).as_deref(),
        Some("playback delay: player 2 60 ms")
    );
    assert_eq!(
        delays_line(&[
            (PlayerId::new(2), 60.0, None),
            (
                PlayerId::new(5),
                163.4,
                Some(Arrivals {
                    every: 50.0,
                    late: 103.4
                })
            )
        ])
        .as_deref(),
        Some(
            "playback delay: player 2 60 ms, player 5 163 ms (a sample every 50 ms, up to 103 ms late)"
        )
    );
}

#[test]
fn the_session_looks_for_callbacks_every_few_milliseconds_until_its_turn() {
    // Nothing left: no wait. Less than a look: what is left. More: one look.
    assert_eq!(look(Duration::ZERO), Duration::ZERO);
    assert_eq!(look(Duration::from_millis(3)), Duration::from_millis(3));
    assert_eq!(look(Duration::from_millis(50)), CALLBACK_LOOK);
}

#[test]
fn a_session_thread_that_failed_is_offline_with_a_reason_and_never_playing() {
    use crate::platform::session::Status;
    let session = Session::default();
    session.set_status(Status::Online { player: 7 });
    session.set_in_world(true);
    session.watch.heard(Instant::now());
    let worker = session.clone();
    let outcome = std::thread::spawn(move || -> Result<(), String> {
        let _held = worker.state.lock();
        panic!("a fault of ours, with the session's lock held");
    })
    .join();
    session.over(outcome);
    let view = session.frame_view();
    assert_eq!(view.status, Status::Offline(FAILED.to_string()));
    assert!(view.me.is_none() && !view.in_world);
    assert!(session.has_ended());
    assert_eq!(session.watch.loss(), None);
}
