// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Several packets of a game in one `PUSH`. Until 2026-12-25 the server took only a packet that came
//! alone for its own: a shot told in the same moment as anything else was lost without a word.
use std::time::Duration;

use romevi_link::Connection;
use romevi_session::packet::ToServer;
use romevi_session::photo::{self, Ask, DEFAULT_WIDTH, PART};
use romevi_session::{Action, Combat, Error, PlayerId, Transform};

use crate::world::budgets::for_resources;
use crate::world::roster::Requester;
use crate::{Server, ServerOptions};

/// The wire as it is pinned, with an example of every packet: `name<tab>text`, a line each.
const WIRE: &str = include_str!("../../../../../docs/design/refactor/pins/wire.txt");
const PISTOL: u32 = 0x6370_1876;
const NINE: u32 = 9;
/// Weapons no example names: each says that the packet beside it was handled.
const MARKS_FROM: u32 = 0x4D00_0000;

/// Every example of what a game sends.
fn examples() -> Vec<&'static str> {
    let found: Vec<&str> = WIRE
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(name, _)| name.starts_with("packet.to_server."))
        .map(|(_, text)| text.trim_end())
        .collect();
    assert!(found.len() > 40, "the examples are not all there");
    found
}

/// A server with one player in its world, and how that player's game is known to it.
fn playing() -> (Server, Connection, Requester) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let mut game = Connection::join(server.local_addr().unwrap(), "player", "").unwrap();
    game.report_loaded(0).unwrap();
    let pose = Transform::new([0.0; 3], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
        .with_combat(Some(Combat {
            weapon: PISTOL,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap();
    game.synchronize_waiting(0, 1, Some(pose), &[], Duration::from_secs(5))
        .unwrap();
    let id = game.player_id;
    let connection = server.shared.lobby.lock().unwrap().seats[&id].connection;
    (server, game, Requester { id, connection })
}

fn shot(pull: u8) -> ToServer {
    ToServer::Shot {
        seen: 0,
        weapon: PISTOL,
        origin: [0.0, 0.0, 0.5],
        direction: [1.0, 0.0, 0.0],
        hit: None,
        shooter: None,
        pull,
    }
}

fn takes(weapon: u32) -> ToServer {
    ToServer::AmmoType { weapon, ammo: NINE }
}

/// Whether the server knows what `weapon` takes: the mark beside another packet arrived.
fn known(server: &Server, id: PlayerId, weapon: u32) -> bool {
    let lobby = server.shared.lobby.lock().unwrap();
    lobby.seats[&id].pouch.type_of(weapon).is_some()
}

#[test]
fn shots_told_together_with_anything_else_all_count() {
    let (server, mut game, asking) = playing();
    server.shared.give_ammo(asking.id, PISTOL, 30).unwrap();
    let sent = game.push_all(&[takes(PISTOL), shot(1), shot(2)]).unwrap();
    assert_eq!(sent, 3);
    assert_eq!(server.shared.ammo_now(asking.id, PISTOL), Some(28));
}

/// A photo of a game is larger than one `PUSH`: its parts behind the first were lost.
#[test]
fn what_does_not_fit_in_one_push_goes_in_the_next() {
    const PARTS: u32 = 5;
    let (server, mut game, asking) = playing();
    let ask = Ask {
        id: 1,
        width: DEFAULT_WIDTH,
        camera: None,
    };
    let png = vec![0; PART * PARTS as usize];
    let parts = photo::parts(&ask, 640, 360, &png).unwrap();
    let mut packets: Vec<ToServer> = parts.into_iter().map(ToServer::PhotoPart).collect();
    packets.push(takes(PISTOL));
    // Nobody here asked for a photo: the server refuses its parts, and takes what is behind them.
    let _ = game.push_all(&packets);
    assert!(!known(&server, asking.id, PISTOL), "all of it fits in one");
    assert!(game.push_every(&packets).is_err());
    assert!(known(&server, asking.id, PISTOL), "the last one came too");
}

#[test]
fn every_kind_has_a_taker_and_takes_nothing_beside_it_along() {
    for (number, example) in (0u32..).zip(examples()) {
        // Some end what the next would need: each kind has a server of its own.
        let (server, _game, asking) = playing();
        let (alone, beside) = (MARKS_FROM + 2 * number, MARKS_FROM + 2 * number + 1);
        let packet = ToServer::decode(example.as_bytes()).unwrap();
        if !for_resources(&packet) {
            let taken = server.shared.own_packet(&asking, packet);
            assert!(taken.is_some(), "nothing takes {example}");
        }
        let bundle = |mark: u32, broken: &str| {
            let mark = String::from_utf8(takes(mark).encode().unwrap()).unwrap();
            format!("{example}\n{broken}{mark}").into_bytes()
        };
        let _ = server.shared.take_packets(&asking, &bundle(alone, ""));
        assert!(known(&server, asking.id, alone), "lost beside {example}");
        // One that cannot be read is refused, and the others count.
        let refused = server
            .shared
            .take_packets(&asking, &bundle(beside, "{\"t\":\"no.such\"}\n"));
        assert!(refused.is_err(), "{example}");
        assert!(
            known(&server, asking.id, beside),
            "lost behind a broken one: {example}"
        );
    }
}

#[test]
fn a_bundle_gets_past_no_rate() {
    const SENT: u8 = 200;
    let (server, _game, asking) = playing();
    let rounds = u32::from(SENT);
    server
        .shared
        .give_ammo(asking.id, PISTOL, rounds.into())
        .unwrap();
    let mut bundle = takes(PISTOL).encode().unwrap();
    for pull in 1..=SENT {
        bundle.push(b'\n');
        bundle.extend(shot(pull).encode().unwrap());
    }
    let answer = server.shared.take_packets(&asking, &bundle);
    assert!(matches!(answer, Err(Error::Rate)), "{answer:?}");
    // At most a second's worth, or two when a second ended meanwhile.
    let spent = rounds - server.shared.ammo_now(asking.id, PISTOL).unwrap();
    let most = 2 * crate::world::fights::MAX_SHOTS_PER_SECOND;
    assert!(spent > 0 && spent <= most, "{spent} shots counted");
}
