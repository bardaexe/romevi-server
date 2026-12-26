// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::features::Features;
use romevi_session::order::{EventAnswer, EventEnd, WorldEvents};
use romevi_session::packet::{EventReport, ToServer};
use serde_json::json;

use super::hosting::{Hosting, Leave};
use super::orders::{Order, State, read};
use super::tick::{taken, tell_support, word};

const CAR_CRASH: u32 = 0x7270_8A7D;
const PLACE: u32 = 0x5003_AFC3;

fn features(world_events: bool, systems: serde_json::Value) -> Features {
    Features::parse(&json!({
        "schema": 2, "revision": 1, "mapRevealed": true, "mapIdleEntry": false,
        "places": {}, "activities": false, "worldEvents": world_events, "systems": systems,
        "bodyPoses": false, "bodyPoseClips": false
    }))
    .unwrap()
}

fn may_host() -> WorldEvents {
    WorldEvents {
        may_host: true,
        held: vec![(CAR_CRASH, PLACE)],
        entities: 24,
    }
}

fn answer(reference: u32, event: Option<u32>, code: u32) -> Order {
    Order::Answer(EventAnswer {
        reference,
        event,
        code,
    })
}

fn end(event: u32) -> Order {
    Order::End(EventEnd {
        event,
        reason: "cancelled".into(),
    })
}

#[test]
fn an_event_is_told_taken_and_over() {
    let mut hosting = Hosting::new();
    assert!(!hosting.holds());
    let started = hosting.started(CAR_CRASH, PLACE);
    assert_eq!(
        started,
        ToServer::EventReport(EventReport::Started {
            reference: 1,
            program: CAR_CRASH,
            entry: PLACE
        })
    );
    assert!(!hosting.accepted(2, 40), "another reference");
    assert!(hosting.accepted(1, 40) && hosting.holds());
    assert_eq!(
        hosting.over(),
        Some(ToServer::EventReport(EventReport::Ended { reference: 1 }))
    );
    assert!(!hosting.holds() && hosting.over().is_none());
    // The next one has a number of its own.
    assert!(matches!(
        hosting.started(CAR_CRASH, PLACE),
        ToServer::EventReport(EventReport::Started { reference: 2, .. })
    ));
}

#[test]
fn a_refused_event_leaves_and_says_nothing_more() {
    let mut state = State::new();
    state.hosting.started(CAR_CRASH, PLACE);
    assert_eq!(taken(&mut state, answer(7, None, 4)), None, "not this one");
    assert_eq!(
        taken(&mut state, answer(1, None, 4)),
        Some(Leave::Refused(4))
    );
    // It is still there until its script is gone, and is told to leave once.
    assert!(state.hosting.holds());
    assert_eq!(taken(&mut state, answer(1, None, 4)), None);
    assert_eq!(taken(&mut state, answer(1, Some(40), 0)), None);
    assert_eq!(state.hosting.over(), None);
    assert!(!state.hosting.holds());
}

#[test]
fn the_server_ends_the_event_it_took() {
    let mut state = State::new();
    assert_eq!(taken(&mut state, end(40)), None, "none is hosted");
    state.hosting.started(CAR_CRASH, PLACE);
    assert_eq!(taken(&mut state, end(40)), None, "not taken yet");
    taken(&mut state, answer(1, Some(40), 0));
    assert_eq!(taken(&mut state, end(41)), None);
    assert_eq!(
        taken(&mut state, end(40)),
        Some(Leave::Ended("cancelled".into()))
    );
    assert_eq!(taken(&mut state, end(40)), None, "once");
    assert_eq!(state.hosting.over(), None);
}

#[test]
fn the_session_s_end_ends_the_event_at_any_time() {
    for take in [false, true] {
        let mut hosting = Hosting::new();
        assert!(!hosting.session_over());
        hosting.started(CAR_CRASH, PLACE);
        if take {
            hosting.accepted(1, 40);
        }
        assert!(hosting.session_over() && !hosting.session_over());
        assert_eq!(hosting.over(), None);
    }
}

#[test]
fn the_hook_is_told_what_the_server_said() {
    let mut state = State::new();
    let on = features(true, json!({"world_events_police": false}));
    assert_eq!(word(&state, Some(&on)), Default::default(), "nothing said");
    taken(&mut state, Order::Word(may_host()));
    let told = word(&state, Some(&on));
    assert!(told.may_host);
    assert_eq!(told.held, [(CAR_CRASH, PLACE)]);
    assert_eq!(
        told.kinds,
        ["world_events_crimes", "world_events_encounters"],
        "police is off, robberies and activities are by default"
    );
    // Off at the owner's switch, or out of the world: nothing may start.
    assert!(!word(&state, Some(&features(false, json!({})))).may_host);
    assert_eq!(word(&state, None), Default::default());
    // One at a time.
    state.hosting.started(CAR_CRASH, PLACE);
    assert!(!word(&state, Some(&on)).may_host);
}

#[test]
fn support_is_told_once_a_session() {
    let mut state = State::new();
    tell_support(&mut state, false);
    tell_support(&mut state, false);
    assert_eq!(
        state.outgoing,
        [ToServer::EventReport(EventReport::Support {
            supported: false
        })]
    );
}

#[test]
fn only_the_events_orders_are_read() {
    use romevi_session::Order as Sent;
    assert_eq!(
        read(&Sent::WorldEvents(may_host())),
        Some(Order::Word(may_host()))
    );
    assert_eq!(
        read(&Sent::FlightRecord(romevi_session::order::FlightRecord {})),
        None
    );
}
