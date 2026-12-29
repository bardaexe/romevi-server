// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Two headless games against a real server on loopback (QUIC) (no resources, so no spawn step): a
//! resource's ped seen by both, its task, its simulator handed over, a player's hits on it
//! ordered until it dies, brought back to life, and a pickup taken once.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_session::entity::{
    Body, EntityId, Kind, ObjectDetail, PackedBody, Report, Role, Task, object_flag, ped, ped_flag,
};
use romevi_session::packet::{Hit, ToServer};
use romevi_session::{Pushed, Transform, Update};
use serde_json::Value;

use crate::{Server, ServerOptions};

const PED_MODEL: u64 = 0x0000_0000_1234_5678;
const PICKUP_MODEL: u64 = 0x0000_0000_0BAD_F00D;
const PISTOL: u32 = 0x6370_1876;
/// `SKEL_Head`'s tag in this game.
const SKEL_HEAD: u32 = 0x34C5_3E77;

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

/// The next event named `name` on a push stream: its first argument.
fn next(stream: &romevi_link::Listener, name: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = crate::heard::orders(packets)
                .into_iter()
                .find(|event| event.name == name)
        {
            return event.args[0].clone();
        }
    }
    panic!("no {name} came");
}

struct Game {
    connection: Connection,
    sequence: u32,
    x: f32,
}

impl Game {
    fn sync(&mut self, reports: &[Report]) -> Update {
        self.sequence += 1;
        self.connection
            .synchronize_waiting(
                0,
                self.sequence,
                Some(pose(self.x)),
                reports,
                std::time::Duration::from_secs(5),
            )
            .unwrap()
    }
}

/// Sync `game` until its view satisfies `test` (maintenance runs every
/// `entities::MAINTAIN_EVERY`): that view.
#[track_caller]
fn until(game: &mut Game, reports: &[Report], test: impl Fn(&Update) -> bool) -> Update {
    let mut last = None;
    for _ in 0..100 {
        let view = game.sync(reports);
        if test(&view) {
            return view;
        }
        last = Some(view.entities);
        thread::sleep(Duration::from_millis(20));
    }
    panic!("the view never came to be: {last:?}");
}

fn entity(update: &Update, id: EntityId) -> Option<&romevi_session::entity::Shared> {
    update.entities.iter().find(|entity| entity.id == id)
}

/// A report of `ped` standing at `x` with `health`, as its simulating game sends it.
fn report(id: EntityId, generation: u32, x: f32, health: f32) -> Report {
    let body = Body {
        engine: health,
        body: 0.0,
        ..Body::at([x, 0.0, 0.0], 0.0)
    };
    Report {
        id,
        generation,
        body: PackedBody::pack(&body).unwrap(),
    }
}

fn serve() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

#[test]
fn two_games_share_a_ped_its_task_its_simulation_its_death_and_a_pickup() {
    let server = serve();
    let shared = Arc::clone(&server.shared);
    let address = server.local_addr().unwrap();
    let join = |name: &str, x: f32| {
        let mut connection = Connection::join(address, name, "").unwrap();
        connection.report_loaded(0).unwrap();
        Game {
            connection,
            sequence: 0,
            x,
        }
    };
    let (mut a, mut b) = (join("alice", 0.0), join("bob", 10.0));
    a.sync(&[]);
    b.sync(&[]);
    let (a_stream, b_stream) = (
        a.connection.listen().unwrap(),
        b.connection.listen().unwrap(),
    );
    let (a_id, b_id) = (a.connection.player_id, b.connection.player_id);

    // A resource makes a ped near A: both games see it, A simulates it.
    let guard = shared
        .create_ped("compound", PED_MODEL, [3.0, 0.0, 0.0], 90.0)
        .unwrap();
    let seen_a = until(&mut a, &[], |view| {
        entity(view, guard).is_some_and(|copy| copy.simulator.is_some())
    });
    let seen_b = b.sync(&[]);
    for view in [&seen_a, &seen_b] {
        let copy = entity(view, guard).expect("both views have the ped");
        assert_eq!(copy.kind, Kind::Ped);
        assert_eq!(copy.model, PED_MODEL);
        assert_eq!(copy.simulator, Some(a_id));
        let detail = copy.detail.ped().expect("a ped's detail");
        assert_eq!(detail.max_health, 200);
        assert_eq!(copy.body.engine, 200.0, "all its health");
    }

    // Its task: the simulating game ends it; another game's word on it is not taken.
    shared
        .decide(|world| {
            let task = Task::go_to([5.0, 0.0, 0.0], 1.0).unwrap();
            world.give_task(guard, task, std::time::Instant::now())
        })
        .unwrap();
    let view = a.sync(&[]);
    let detail = entity(&view, guard).unwrap().detail.ped().unwrap().clone();
    assert!(matches!(detail.task, Task::GoTo { .. }));
    assert_eq!(detail.task_number, 1);
    b.connection
        .push(&ToServer::TaskEnded {
            entity: guard.get(),
            number: 1,
        })
        .unwrap();
    a.connection
        .push(&ToServer::TaskEnded {
            entity: guard.get(),
            number: 1,
        })
        .unwrap();
    let ended = (0..50).any(|_| {
        thread::sleep(Duration::from_millis(20));
        let view = b.sync(&[]);
        entity(&view, guard)
            .and_then(|copy| copy.detail.ped())
            .is_some_and(|detail| detail.flags & ped_flag::TASK_ENDED != 0)
    });
    assert!(ended, "A's word ends the task");

    // A goes far: B, near the ped, simulates it under a new generation and takes it up.
    a.x = 150.0;
    a.sync(&[]);
    let view = until(&mut b, &[], |view| {
        entity(view, guard).is_some_and(|copy| copy.simulator == Some(b_id))
    });
    let copy = entity(&view, guard).unwrap();
    assert_eq!(copy.simulator, Some(b_id), "handed over to B");
    let generation = copy.generation;
    assert!(generation > 1, "a hand-over raises the generation");
    // A's word on it is no longer taken; B's is.
    a.sync(&[report(guard, generation, 40.0, 200.0)]);
    b.sync(&[report(guard, generation, 3.0, 200.0)]);
    let view = b.sync(&[report(guard, generation, 3.0, 200.0)]);
    assert_eq!(entity(&view, guard).unwrap().body.position[0], 3.0);

    // B shoots it: the server judges, lowers its health and orders it.
    let shoot = |game: &mut Game| {
        game.connection
            .push(&ToServer::Shot {
                seen: shared.clock(),
                weapon: PISTOL,
                origin: [10.0, 0.0, 1.0],
                direction: [-1.0, 0.0, 0.0],
                hit: Some(Hit {
                    target: u64::from(guard.get()),
                    point: [3.5, 0.0, 1.0],
                    bone: SKEL_HEAD,
                }),
                shooter: None,
                pull: 0,
            })
            .unwrap();
    };
    shoot(&mut b);
    let damage = next(&b_stream, "damage");
    assert_eq!(damage["target"], u64::from(guard.get()));
    assert_eq!(damage["attacker"], b_id.get());
    assert_eq!(damage["health"], 150.0);
    assert_eq!(damage["dead"], false);
    assert_eq!(damage["bone"], SKEL_HEAD, "the bone travels with the order");
    // A report does not raise the health the server keeps (as A sees it: a simulating game is
    // not sent back the state of what it simulates).
    b.sync(&[report(guard, generation, 3.5, 200.0)]);
    until(&mut a, &[], |view| {
        entity(view, guard)
            .is_some_and(|copy| copy.body.position[0] == 3.5 && copy.body.engine == 150.0)
    });
    for left in [100.0, 50.0, 0.0] {
        b.sync(&[]);
        shoot(&mut b);
        let damage = next(&b_stream, "damage");
        assert_eq!(damage["health"], left);
        assert_eq!(damage["dead"], left == 0.0);
    }
    until(&mut a, &[], |view| {
        entity(view, guard).is_some_and(|copy| copy.body.flags & ped::DEAD != 0)
    });
    // Dead: a hit on it is refused.
    shoot(&mut b);
    assert_eq!(next(&b_stream, "refused")["code"], 3);

    // A resource revives it: every game sees it alive with all its health, under a new
    // generation; its simulator's report of the dead body before it does not kill it again.
    shared.revive_ped(guard, None).unwrap();
    let view = until(&mut a, &[], |view| {
        entity(view, guard).is_some_and(|copy| copy.body.flags & ped::DEAD == 0)
    });
    let copy = entity(&view, guard).unwrap();
    assert_eq!(copy.body.engine, 200.0);
    let revived = copy.generation;
    assert!(revived > generation, "a revive raises the generation");
    b.sync(&[report(guard, generation, 3.5, 0.0)]);
    let view = b.sync(&[report(guard, revived, 3.5, 200.0)]);
    let copy = entity(&view, guard).unwrap();
    assert_eq!(copy.body.flags & ped::DEAD, 0, "alive in B's view too");
    let detail = copy.detail.ped().unwrap();
    assert_eq!(detail.task, Task::Stand);
    // Once is enough: a living ped is not revived again.
    assert!(shared.revive_ped(guard, None).is_err());

    // An invincible ped refuses every hit.
    let other = shared
        .create_ped("compound", PED_MODEL, [12.0, 0.0, 0.0], 0.0)
        .unwrap();
    shared
        .world(|world| world.set_ped(other, |detail| detail.flags |= ped_flag::INVINCIBLE))
        .unwrap();
    b.sync(&[]);
    b.connection
        .push(&ToServer::Shot {
            seen: shared.clock(),
            weapon: PISTOL,
            origin: [10.0, 0.0, 1.0],
            direction: [1.0, 0.0, 0.0],
            hit: Some(Hit {
                target: u64::from(other.get()),
                point: [12.0, 0.0, 1.0],
                bone: 0,
            }),
            shooter: None,
            pull: 0,
        })
        .unwrap();
    assert_eq!(next(&b_stream, "refused")["code"], 10);

    // A pickup between them, with no respawn: the first to claim it has it, once.
    a.x = 11.0;
    a.sync(&[]);
    let pickup = shared
        .create_object(
            "compound",
            PICKUP_MODEL,
            ([10.5, 0.0, 0.0], 0.0),
            ObjectDetail::new(Role::Pickup, object_flag::FROZEN),
            None,
        )
        .unwrap();
    let view = until(&mut a, &[], |view| entity(view, pickup).is_some());
    let copy = entity(&view, pickup).unwrap();
    assert_eq!(
        copy.simulator, None,
        "a frozen object is nobody's to simulate"
    );
    b.connection
        .push(&ToServer::Take {
            entity: pickup.get(),
        })
        .unwrap();
    let answer = next(&b_stream, "pickup");
    assert_eq!(answer["granted"], true);
    a.connection
        .push(&ToServer::Take {
            entity: pickup.get(),
        })
        .unwrap();
    let answer = next(&a_stream, "pickup");
    assert_eq!(answer["granted"], false);
    assert!(
        matches!(answer["code"].as_u64(), Some(1 | 2)),
        "taken or gone: {answer}"
    );
    // Without a respawn it leaves the world.
    until(&mut a, &[], |view| entity(view, pickup).is_none());
    // Its maker stops: what it made leaves the world.
    assert!(entity(&a.sync(&[]), other).is_some());
    shared.resource_stopped("compound");
    until(&mut a, &[], |view| entity(view, other).is_none());
}

#[test]
fn a_ped_s_death_carries_the_killing_blow_s_bone_and_the_part_the_server_names() {
    let ped = EntityId::new(1_048_577).unwrap();
    let (source, event) = crate::world::peds::died_event(ped, Some(2), PISTOL, SKEL_HEAD).unwrap();
    assert_eq!(
        (source, event.name.as_str()),
        (2, crate::world::peds::PED_DIED)
    );
    let died = &event.args[0];
    assert_eq!(died["ped"], 1_048_577);
    assert_eq!(died["bone"], SKEL_HEAD);
    assert_eq!(died["part"], "head");
    // A death with no blow the server took: no bone, no part.
    let (_, event) = crate::world::peds::died_event(ped, None, 0, 0).unwrap();
    assert_eq!(event.args[0]["bone"], 0);
    assert_eq!(event.args[0]["part"], Value::Null);
}

/// A ped falls once its simulating game said it can make one fall; a fall before it said so, and a second one while the ped is down, are refused.
#[test]
fn a_ped_falls_only_where_its_simulating_game_said_it_can() {
    use crate::world::peds::NoFall;
    use romevi_session::entity::PedSupport;
    let server = serve();
    let shared = Arc::clone(&server.shared);
    let address = server.local_addr().unwrap();
    let mut connection = Connection::join(address, "alice", "").unwrap();
    connection.report_loaded(0).unwrap();
    let mut a = Game {
        connection,
        sequence: 0,
        x: 0.0,
    };
    a.sync(&[]);
    let guard = shared
        .create_ped("compound", PED_MODEL, [3.0, 0.0, 0.0], 90.0)
        .unwrap();
    until(&mut a, &[], |view| {
        entity(view, guard).is_some_and(|copy| copy.simulator.is_some())
    });
    // Nothing said yet: as good as no.
    assert_eq!(shared.knock_down(guard, 2000), Err(NoFall::Unsupported));
    let able = ToServer::PedSupport(PedSupport { knock_down: true });
    a.connection.push(&able).unwrap();
    let fell = (0..50).any(|_| {
        thread::sleep(Duration::from_millis(20));
        shared.knock_down(guard, 2000).is_ok()
    });
    assert!(fell, "the game's word is taken");
    assert_eq!(shared.knock_down(guard, 2000), Err(NoFall::Down));
}
