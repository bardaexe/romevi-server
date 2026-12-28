// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Voice.OnTalkingChanged` end to end: a game's frame of speech over the loopback reaches a
//! script as a start, through the resources' own queue, and the clock moved past the hang as a
//! stop.
use super::host::Host;
use super::service::{Request, Service};
use super::tests::{Fixture, SEEN, seen};
use super::{exchange::PlayerList, hooks, thread};
use crate::world::voice::TALKING_HANG;
use crate::{Server, ServerOptions};
use romevi_link::Connection;
use romevi_session::Transform;
use romevi_session::datagram::voice;
use serde_json::json;
use std::time::{Duration, Instant};

/// How long the test waits for the server.
const WAIT: Duration = Duration::from_secs(5);

/// A game in the world of `server`, `x` metres along the first axis.
fn enter(server: &Server, name: &str, x: f32) -> Connection {
    let address = server.local_addr().unwrap();
    let mut game = Connection::join(address, name, "").unwrap();
    game.report_loaded(0).unwrap();
    let pose = Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap());
    game.synchronize_waiting(0, 1, pose, &[], WAIT).unwrap();
    game
}

#[test]
fn a_game_s_speech_starts_talking_and_the_moved_clock_stops_it() {
    let fixture = Fixture::new();
    let script = "Voice.OnTalkingChanged(function(p, talking) seen(p.Id, talking) end)";
    fixture.resource(
        "talk",
        "scripts = ['server.lua']",
        &format!("{SEEN}\n{script}"),
    );
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_voice(30.0).unwrap();
    server.serve_in_background();
    let hub = &server.shared;
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["talk".into()],
        Some(std::sync::Arc::downgrade(hub)),
    )
    .unwrap();
    let speaker = enter(&server, "speaker", 0.0);
    let _listener = enter(&server, "listener", 2.0);
    let id = speaker.player_id.get();
    // The resources' queue, read by this test instead of the resources' thread.
    let (sender, requests) = super::queue::queue();
    let service = Service {
        requests: sender,
        heard: Default::default(),
    };
    assert!(hub.resources.set(service).is_ok());
    for sequence in 1..=2 {
        speaker
            .voice_lane()
            .send(&voice::speak(sequence, b"opus").unwrap())
            .unwrap();
    }
    let started = loop {
        let request = requests.next(WAIT).expect("the start is told");
        let talking = matches!(&request, Request::Events(events)
            if events.iter().any(|(_, event)| event.name == crate::world::voice::TALKING));
        if talking {
            break request;
        }
    };
    let mut entity_hooks = hooks::EntityHooks::default();
    let mut list = PlayerList::default();
    let mut turn = |host: &mut Host, request| {
        thread::serve(
            hub,
            host,
            (&mut entity_hooks, &mut list),
            (None, vec![request]),
        );
        seen(host)
    };
    // Two frames are one start.
    assert_eq!(turn(&mut host, started), [vec![json!(id), json!(true)]]);
    let stopped = hub.voice_quiet(Instant::now() + WAIT + TALKING_HANG);
    assert_eq!(
        turn(&mut host, Request::Events(stopped)),
        [vec![json!(id), json!(false)]]
    );
}
