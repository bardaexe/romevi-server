use crate::{Server, ServerOptions};
use romevi_session::{
    Connection, Motion, Transform,
    shared_world::entities::{Kind, Pose, Spawn, Task, Update},
};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};
#[test]
fn two_tcp_clients_share_entity_identity_and_disconnect_transfers_simulation() {
    let mut random = [0; 8];
    getrandom::fill(&mut random).unwrap();
    let base =
        std::env::temp_dir().join(format!("romevi-world-wire-{}", u64::from_le_bytes(random)));
    std::fs::create_dir(&base).unwrap();
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap();
    server.set_world(&base.join("world.sqlite"), None).unwrap();
    let population = base.join("population.json");
    std::fs::write(
        &population,
        serde_json::to_vec(&vec![Spawn {
            key: "measured-test-car".into(),
            kind: Kind::Vehicle,
            model: 0x1234,
            driver_model: None,
            pose: Pose {
                position: [0.0; 3],
                heading: 0.0,
                velocity: [0.0; 3],
            },
            task: Task::Parked,
        }])
        .unwrap(),
    )
    .unwrap();
    server.set_population(&population).unwrap();
    let world = server.shared.world.get().unwrap().id.clone();
    let address = server.local_addr().unwrap();
    let listener = server.listener.try_clone().unwrap();
    let shared = Arc::clone(&server.shared);
    let (closed, receive) = mpsc::channel();
    let accept = thread::spawn(move || {
        let workers = (0..2)
            .map(|index| {
                let (socket, _) = listener.accept().unwrap();
                let shared = Arc::clone(&shared);
                let closed = closed.clone();
                thread::spawn(move || {
                    let result = shared.serve(socket);
                    assert!(result.is_err());
                    closed.send(index).unwrap();
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            worker.join().unwrap();
        }
    });
    let mut first = Connection::join(address, "first", "").unwrap();
    let mut second = Connection::join(address, "second", "").unwrap();
    // A client still preparing its world has no simulation authority yet.
    let bootstrap = Update {
        world: world.clone(),
        capabilities: 0,
        reports: Vec::new(),
    };
    assert!(first.world_entities(&bootstrap).is_err());
    for (client, x) in [(&mut first, 0.0), (&mut second, 5.0)] {
        let snapshot = client.snapshot().unwrap();
        client.report_loaded(snapshot.world_epoch).unwrap();
        client
            .synchronize(
                snapshot.world_epoch,
                Motion {
                    sequence: 1,
                    transform: Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap()),
                },
            )
            .unwrap();
    }
    let update = || Update {
        world: world.clone(),
        capabilities: romevi_session::shared_world::entities::VEHICLES,
        reports: Vec::new(),
    };
    let mut invalid = update();
    invalid.capabilities = 128;
    assert!(first.world_entities(&invalid).is_err());
    let a = first.world_entities(&update()).unwrap().entities.remove(0);
    let b = second.world_entities(&update()).unwrap().entities.remove(0);
    assert_eq!(a, b);
    assert_eq!(a.owner, Some(first.player_id.get()));
    drop(first);
    assert_eq!(receive.recv_timeout(Duration::from_secs(3)).unwrap(), 0);
    let after = second.world_entities(&update()).unwrap().entities.remove(0);
    assert_eq!(after.id, a.id);
    assert_eq!(after.owner, Some(second.player_id.get()));
    assert!(after.generation > a.generation);
    drop(second);
    assert_eq!(receive.recv_timeout(Duration::from_secs(3)).unwrap(), 1);
    accept.join().unwrap();
    drop(server);
    std::fs::remove_dir_all(base).unwrap();
}
