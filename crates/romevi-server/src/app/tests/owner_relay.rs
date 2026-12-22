// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A server behind the relays its owner hosts, on loopback with real UDP: the relay library runs
//! in the test, the server links to it from its game socket, and headless players join through
//! the relay's players' port with the server's key pinned.

use std::{
    net::SocketAddr,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use romevi_link::Connection;
use romevi_quic::Trust;
use romevi_relay::{Relay, Secret, flows::FlowLimits, log::Level};
use romevi_session::{
    Transform,
    datagram::voice::{self, Heard},
};

use crate::{RelaySettings, Server, ServerOptions};

/// The longest anything here may take: a bound, never a wait the test depends on.
const WITHIN: Duration = Duration::from_secs(20);
/// How often a bounded wait looks again.
const LOOK_EVERY: Duration = Duration::from_millis(10);

fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

/// A relay on this PC for `secret`, on the given ports (0 for any).
fn relay_on(secret: &Secret, players: SocketAddr, link: SocketAddr) -> Relay {
    let config = romevi_relay::RelaySettings {
        players,
        link,
        secret: secret.clone(),
        public: None,
        limits: FlowLimits::default(),
        verbosity: Level::Info,
    };
    // A port a stopped relay held may take a moment to be free again.
    eventually("the relay's ports", || Relay::start(&config).ok())
}

fn relay(secret: &Secret) -> Relay {
    relay_on(secret, loopback(), loopback())
}

/// A server without accounts on this PC, with voice, linked to `relays`.
fn serve(secret: &Secret, relays: &[&Relay]) -> Server {
    let server = Server::bind(ServerOptions {
        listen: loopback(),
        capacity: 8,
        key: String::new(),
    })
    .unwrap();
    server.set_voice(30.0).unwrap();
    server.serve_in_background();
    let names = relays
        .iter()
        .map(|relay| relay.link_address().unwrap().to_string())
        .collect();
    server
        .start_relays(&RelaySettings {
            relays: names,
            secret: Some(secret.clone()),
            direct: false,
        })
        .unwrap();
    server
}

/// Waits (at most [`WITHIN`]) until `ready` gives something.
fn eventually<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + WITHIN;
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < until, "{what} never came");
        thread::sleep(LOOK_EVERY);
    }
}

/// Waits until the server lists `relay`'s players' port.
fn listed(server: &Server, relay: &Relay) {
    let wanted = relay.players_address().port();
    eventually("the relay's listing", || {
        server
            .shared
            .owner_relays
            .primary()
            .filter(|players| players.port() == wanted)
    });
}

fn pose(x: f32) -> Option<Transform> {
    Some(Transform::new([x, 0.0, 0.0], 0.0).expect("a pose"))
}

/// A headless player in the world through `relay`, pinned to the server's key.
fn enter(server: &Server, relay: &Relay, name: &str, x: f32) -> Connection {
    let trust = Trust::Key(server.server_key());
    let mut game =
        Connection::join_with_launcher(relay.players_address(), trust, name, "", None, None)
            .unwrap();
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(0, 1, pose(x), &[], WITHIN)
        .unwrap();
    game
}

/// The server's QUIC connection that holds `game`'s seat.
fn seat_connection(server: &Server, game: &Connection) -> romevi_quic::Connection {
    let number = server.shared.lobby.lock().unwrap().seats[&game.player_id].connection;
    server.shared.links.lock().unwrap().by_number[&number].clone()
}

#[test]
fn a_player_joins_through_the_relay_with_its_own_address() {
    let secret = Secret::generate();
    let relay = relay(&secret);
    let server = serve(&secret, &[&relay]);
    listed(&server, &relay);
    let mut game = enter(&server, &relay, "relayed", 0.0);
    game.synchronize_waiting(0, 2, pose(1.0), &[], WITHIN)
        .unwrap();
    let quic = seat_connection(&server, &game);
    let link = relay.link_address().unwrap();
    assert_eq!(quic.via(), Some(link));
    let remote = quic.remote_address().unwrap();
    assert_ne!(remote, relay.players_address(), "the player's own address");
    assert!(remote.ip().is_loopback());
    assert_eq!(server.shared.endpoint.tunnel_route(remote), Some(link));
    assert_eq!(relay.server(), Some(server.local_addr().unwrap()));
    // The relay counts the player's flow as verified.
    eventually("the relay's verified flow", || {
        (relay.stats().verified >= 1).then_some(())
    });
}

#[test]
fn voice_reaches_another_relayed_player() {
    let secret = Secret::generate();
    let relay = relay(&secret);
    let server = serve(&secret, &[&relay]);
    listed(&server, &relay);
    let speaker = enter(&server, &relay, "speaker", 0.0);
    let mut listener = enter(&server, &relay, "listener", 2.0);
    // Voice is not sent again when it is lost, so the speaker talks until one frame is heard.
    let (lane, mut spoken) = (speaker.voice_lane(), 0);
    let mut sequence = 10;
    let frame = eventually("the voice", || {
        spoken += 1;
        lane.send(&voice::speak(spoken, b"opus").unwrap()).unwrap();
        sequence += 1;
        listener.synchronize(0, sequence, pose(2.0)).unwrap();
        listener.voice_lane().take().pop()
    });
    let frame = voice::relayed(&frame).unwrap();
    assert_eq!(frame.speaker, speaker.player_id.get());
    assert_eq!(
        frame.heard,
        Heard::Near {
            range: 30.0,
            at: [0.0; 3]
        }
    );
    assert_eq!(frame.speech, &b"opus"[..]);
}

#[test]
fn a_file_downloads_through_the_relay_byte_for_byte() {
    let secret = Secret::generate();
    let relay = relay(&secret);
    let server = serve(&secret, &[&relay]);
    listed(&server, &relay);
    let game = enter(&server, &relay, "downloader", 0.0);
    let size = romevi_session::nui::MAX_FILE;
    let bytes: Vec<u8> = (0..size as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let name = romevi_session::resource::hash(&bytes);
    {
        let mut blobs = server.shared.blobs.write().unwrap();
        let mut all = (**blobs).clone();
        all.insert(name.clone(), Arc::new(bytes.clone()));
        *blobs = Arc::new(all);
    }
    let mut files = game.files().unwrap();
    let mut got = Vec::with_capacity(size);
    while got.len() < size {
        got.extend(files.blob_chunk(&name, size, got.len()).unwrap());
    }
    assert!(got == bytes, "the file came changed");
}

#[test]
fn a_restarted_relay_is_linked_again_and_players_join() {
    let secret = Secret::generate();
    let mut first = relay(&secret);
    let (players, link) = (first.players_address(), first.link_address().unwrap());
    let server = serve(&secret, &[&first]);
    listed(&server, &first);
    // Stopping tells the server; dropping frees the ports for the next start.
    first.stop();
    drop(first);
    eventually("the relay going down", || {
        server.shared.owner_relays.primary().is_none().then_some(())
    });
    let again = relay_on(&secret, players, link);
    listed(&server, &again);
    let game = enter(&server, &again, "after", 0.0);
    assert_eq!(seat_connection(&server, &game).via(), Some(link));
}

#[test]
fn with_the_first_relay_stopped_the_second_is_listed() {
    let secret = Secret::generate();
    let mut first = relay(&secret);
    let second = relay(&secret);
    let server = serve(&secret, &[&first, &second]);
    listed(&server, &first);
    eventually("the second relay's link", || second.server());
    first.stop();
    listed(&server, &second);
    enter(&server, &second, "second-relay", 0.0);
}

#[test]
fn a_wrong_server_key_through_the_relay_fails_as_identity() {
    let secret = Secret::generate();
    let relay = relay(&secret);
    let server = serve(&secret, &[&relay]);
    listed(&server, &relay);
    let other = crate::app::server::fresh_identity().unwrap().fingerprint();
    assert_ne!(other, server.server_key());
    let error = Connection::join_with_launcher(
        relay.players_address(),
        Trust::Key(other),
        "impostor",
        "",
        None,
        None,
    )
    .err()
    .expect("refused");
    assert!(
        matches!(error, romevi_session::Error::Identity),
        "{error:?}"
    );
}
