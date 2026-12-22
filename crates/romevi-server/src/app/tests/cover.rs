// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Hits and boxes that block sight (`hit_cover`): a target the shooter's game was not shown is
//! refused as unseen, one behind a box as covered, one round the box's end is taken, and with
//! `log` such hits are taken and counted.
use std::time::Duration;

use romevi_link::{Connection, Listener};
use romevi_session::packet::{Hit, ToServer};
use romevi_session::{Action, Combat, PlayerId, Pushed, Transform};

use crate::config::occluder::OccluderLine;
use crate::{Server, ServerOptions};

const PISTOL: u32 = 0x6370_1876;
/// The victim's place: past `visibility_near`, within a pistol's reach.
const VICTIM_AT: f32 = 20.0;
const WAIT: Duration = Duration::from_secs(5);

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
        .with_combat(Some(Combat {
            weapon: PISTOL,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap()
}

/// The next `damage` or `refused` order: its name and its code (0 for damage).
fn answer(stream: &Listener) -> (String, i64) {
    let until = std::time::Instant::now() + WAIT;
    while std::time::Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = crate::heard::orders(packets).into_iter().find(|event| {
                event.name == romevi_session::order::DAMAGE
                    || event.name == romevi_session::order::REFUSED
            })
        {
            let code = event.args[0]["code"].as_i64().unwrap_or(0);
            return (event.name, code);
        }
    }
    panic!("no order came");
}

/// A server with `hit_cover` set to `cover` and box `wall` up, a shooter at 0 and a victim at
/// [`VICTIM_AT`], each synced twice so the shooter's view is made with the box.
fn fight(cover: &str, wall: Option<OccluderLine>) -> (Server, Connection, Connection, Listener) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("hit_cover".to_owned(), cover.to_owned());
    if let Some(wall) = wall {
        server.shared.name_occluder(&wall).unwrap();
    }
    let address = server.local_addr().unwrap();
    let mut shooter = Connection::join(address, "shooter", "").unwrap();
    let mut victim = Connection::join(address, "victim", "").unwrap();
    for sequence in 1..=2 {
        for (client, x) in [(&mut shooter, 0.0), (&mut victim, VICTIM_AT)] {
            if sequence == 1 {
                client.report_loaded(0).unwrap();
            }
            client
                .synchronize_waiting(0, sequence, Some(pose(x)), &[], WAIT)
                .unwrap();
        }
    }
    shooter
        .synchronize_waiting(0, 3, Some(pose(0.0)), &[], WAIT)
        .unwrap();
    let stream = shooter.listen().unwrap();
    (server, shooter, victim, stream)
}

fn shoot(server: &Server, shooter: &mut Connection, target: PlayerId) {
    shooter
        .push(&ToServer::Shot {
            seen: server.shared.clock(),
            weapon: PISTOL,
            origin: [0.0, 0.0, 1.0],
            direction: [1.0, 0.0, 0.0],
            hit: Some(Hit {
                target: target.get(),
                point: [VICTIM_AT, 0.0, 1.0],
                bone: 0,
            }),
            shooter: None,
            pull: 0,
        })
        .unwrap();
}

/// A wall halfway, `wide` metres across.
fn wall(wide: f32) -> OccluderLine {
    OccluderLine {
        name: "wall".to_owned(),
        center: [VICTIM_AT / 2.0, 0.0, 0.0],
        size: [0.5, wide, 40.0],
        heading: 0.0,
    }
}

/// So wide nothing sees round it.
const WIDE: f32 = 60.0;
/// So narrow the shooter's eye, a step aside, sees round it.
const NARROW: f32 = 1.0;

#[test]
fn a_target_the_shooter_s_game_was_not_shown_is_refused_as_unseen() {
    let (server, mut shooter, victim, stream) = fight("refuse", Some(wall(WIDE)));
    let (one, two) = (shooter.player_id.get(), victim.player_id.get());
    assert!(!server.shared.can_see(one, two));
    shoot(&server, &mut shooter, victim.player_id);
    assert_eq!(
        answer(&stream),
        (romevi_session::order::REFUSED.to_owned(), 12)
    );
}

#[test]
fn a_target_shown_but_behind_a_box_is_refused_as_covered_and_round_its_end_is_taken() {
    let (server, mut shooter, victim, stream) = fight("refuse", Some(wall(WIDE)));
    let (one, two) = (shooter.player_id.get(), victim.player_id.get());
    // A resource shows the victim to the shooter whatever stands between.
    assert!(server.shared.set_shown_to("teams", (one, two), Some(true)));
    shooter
        .synchronize_waiting(0, 4, Some(pose(0.0)), &[], WAIT)
        .unwrap();
    assert!(server.shared.can_see(one, two));
    shoot(&server, &mut shooter, victim.player_id);
    assert_eq!(
        answer(&stream),
        (romevi_session::order::REFUSED.to_owned(), 13)
    );
    // A narrow post: a ray from round the shooter passes it.
    let (server, mut shooter, victim, stream) = fight("refuse", Some(wall(NARROW)));
    assert!(
        server
            .shared
            .can_see(shooter.player_id.get(), victim.player_id.get())
    );
    shoot(&server, &mut shooter, victim.player_id);
    assert_eq!(answer(&stream).0, romevi_session::order::DAMAGE);
}

#[test]
fn with_log_a_hit_through_a_box_is_taken_and_counted() {
    let (server, mut shooter, victim, stream) = fight("log", Some(wall(WIDE)));
    shoot(&server, &mut shooter, victim.player_id);
    assert_eq!(answer(&stream).0, romevi_session::order::DAMAGE);
    let counts = server.shared.world(|world| world.sight.counts);
    assert_eq!((counts.refused, counts.would_refuse), (0, 1));
    // Without boxes nothing is checked or counted.
    let (server, mut shooter, victim, stream) = fight("refuse", None);
    shoot(&server, &mut shooter, victim.player_id);
    assert_eq!(answer(&stream).0, romevi_session::order::DAMAGE);
    let counts = server.shared.world(|world| world.sight.counts);
    assert_eq!((counts.refused, counts.would_refuse), (0, 0));
}
