// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' queue while their thread is away (a refresh), read by the test.

use super::queue::{GAME_WAITING, MAX_WAITING_BYTES, NotTaken, Queue, queue};
use super::service::Request;
use romevi_session::resource::Event;
use serde_json::json;
use std::{sync::mpsc, time::Duration};

fn event(number: u64) -> Request {
    let event = Event::new("test", vec![json!(number)]).unwrap();
    Request::Events(vec![(number, event)])
}

/// `size` bytes from player `player`'s game.
fn push(player: u64, size: usize) -> Request {
    let (reply, _) = mpsc::sync_channel(1);
    Request::Push(player, 1, vec![0; size], reply)
}

fn taken(queue: &Queue, request: Request) -> bool {
    queue.put(request).is_ok()
}

#[test]
fn every_event_waits_in_order_while_the_resources_are_away() {
    let (queue, requests) = queue();
    // Far more than a refresh of a full server brings.
    const MANY: u64 = 100_000;
    for number in 0..MANY {
        assert!(taken(&queue, event(number)));
    }
    for number in 0..MANY {
        let Ok(Request::Events(events)) = requests.next(Duration::ZERO) else {
            panic!("event {number} was lost");
        };
        assert_eq!(events[0].0, number);
    }
    assert!(requests.next(Duration::ZERO).is_err());
}

#[test]
fn a_game_that_sends_too_much_is_refused_alone() {
    let (queue, requests) = queue();
    for _ in 0..GAME_WAITING {
        assert!(taken(&queue, push(1, 1)));
    }
    assert!(!taken(&queue, push(1, 1)));
    // Another player's game and the server's own events are not.
    assert!(taken(&queue, push(2, 1)));
    assert!(taken(&queue, event(1)));
    // One read, one more taken.
    requests.next(Duration::ZERO).unwrap();
    assert!(taken(&queue, push(1, 1)));
    assert!(!taken(&queue, push(1, 1)));
}

#[test]
fn games_leave_the_server_s_events_their_memory_and_the_memory_is_given_back() {
    let (queue, requests) = queue();
    let quarter = MAX_WAITING_BYTES / 4;
    assert!(taken(&queue, push(1, quarter)));
    assert!(!taken(&queue, push(2, quarter)), "half is the games'");
    assert!(taken(&queue, event(1)));
    let line = |size| Request::Console(" ".repeat(size));
    assert!(taken(&queue, line(quarter)));
    assert!(taken(&queue, line(quarter)));
    assert!(matches!(
        queue.put(line(quarter)),
        Err(NotTaken::Full(Request::Console(_)))
    ));
    while requests.next(Duration::ZERO).is_ok() {}
    assert!(taken(&queue, push(2, quarter)));
}

#[test]
fn a_stop_goes_before_all_that_waits() {
    let (queue, requests) = queue();
    assert!(taken(&queue, event(1)));
    let (done, _stopped) = mpsc::sync_channel(1);
    queue.close(done);
    assert!(matches!(
        requests.next(Duration::ZERO),
        Ok(Request::Shutdown(_))
    ));
    assert!(matches!(
        requests.next(Duration::ZERO),
        Ok(Request::Events(_))
    ));
    drop(requests);
    assert!(matches!(queue.put(event(2)), Err(NotTaken::Gone(_))));
}
