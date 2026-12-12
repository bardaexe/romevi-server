use super::*;
use wire::{Pose, Report, Task};
fn spawn() -> Spawn {
    Spawn {
        key: "measured-car-1".into(),
        kind: Kind::Vehicle,
        model: 0x1234,
        driver_model: None,
        pose: Pose {
            position: [0.0, 0.0, 0.0],
            heading: 0.0,
            velocity: [0.0; 3],
        },
        task: Task::Parked,
    }
}
fn update(reports: Vec<Report>) -> Update {
    Update {
        world: "a".repeat(32),
        capabilities: wire::VEHICLES,
        reports,
    }
}
fn report(entity: &Entity, sequence: u64, x: f32) -> Report {
    Report {
        id: entity.id,
        generation: entity.generation,
        sequence,
        pose: Pose {
            position: [x, 0.0, 0.0],
            ..entity.pose
        },
    }
}
#[test]
fn one_world_hands_over_immediately_and_rejects_old_owner_and_old_generation() {
    let now = Instant::now();
    let players = [(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])];
    let mut store = Store::open(Path::new(":memory:")).unwrap();
    store.seed(&[spawn()]).unwrap();
    let first = store
        .exchange(1, update(vec![]), &players, now)
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(first.owner, Some(1));
    let second = store
        .exchange(
            2,
            update(vec![]),
            &players,
            now + Duration::from_millis(100),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(first, second);
    let moved = store
        .exchange(
            1,
            update(vec![report(&first, 1, 1.0)]),
            &players,
            now + Duration::from_millis(200),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(moved.pose.position, [1.0, 0.0, 0.0]);
    store
        .disconnect(1, &players[1..], now + Duration::from_millis(300))
        .unwrap();
    let handed = store
        .exchange(
            2,
            update(vec![]),
            &players[1..],
            now + Duration::from_millis(400),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(handed.id, first.id);
    assert_eq!(handed.owner, Some(2));
    assert!(handed.generation > first.generation);
    let stale = store
        .exchange(
            2,
            update(vec![report(&first, 99, 2.0)]),
            &players[1..],
            now + Duration::from_millis(500),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(stale.pose.position, [1.0, 0.0, 0.0]);
    let forged = store
        .exchange(
            1,
            update(vec![report(&handed, 999, 3.0)]),
            &players,
            now + Duration::from_millis(600),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(forged.owner, Some(2));
    assert_eq!(forged.pose.position, [1.0, 0.0, 0.0]);
    let accepted = store
        .exchange(
            2,
            update(vec![report(&handed, 1, 2.0)]),
            &players,
            now + Duration::from_millis(700),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(accepted.pose.position, [2.0, 0.0, 0.0]);
}
#[test]
fn missing_reports_expire_and_teleports_and_replays_do_not_move_entities() {
    let now = Instant::now();
    let players = [(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])];
    let mut store = Store::open(Path::new(":memory:")).unwrap();
    store.seed(&[spawn()]).unwrap();
    let first = store
        .exchange(1, update(vec![]), &players, now)
        .unwrap()
        .entities
        .remove(0);
    let bad = store
        .exchange(
            1,
            update(vec![report(&first, 1, 1000.0)]),
            &players,
            now + Duration::from_millis(50),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(bad.pose, first.pose);
    let moved = store
        .exchange(
            1,
            update(vec![report(&first, 2, 1.0)]),
            &players,
            now + Duration::from_millis(100),
        )
        .unwrap()
        .entities
        .remove(0);
    let replayed = store
        .exchange(
            1,
            update(vec![report(&first, 1, 0.0)]),
            &players,
            now + Duration::from_millis(200),
        )
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(replayed.pose, moved.pose);
    let next = store
        .exchange(2, update(vec![]), &players, now + Duration::from_secs(4))
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(next.owner, Some(2));
    assert!(next.generation > first.generation);
}
#[test]
fn persistent_car_keeps_identity_and_position_without_reusing_ownership() {
    let mut random = [0; 8];
    getrandom::fill(&mut random).unwrap();
    let path = std::env::temp_dir().join(format!(
        "romevi-entities-{}.sqlite",
        u64::from_le_bytes(random)
    ));
    let now = Instant::now();
    let players = [(1, [0.0; 3])];
    let mut store = Store::open(&path).unwrap();
    store.seed(&[spawn()]).unwrap();
    let first = store
        .exchange(1, update(vec![]), &players, now)
        .unwrap()
        .entities
        .remove(0);
    store
        .exchange(
            1,
            update(vec![report(&first, 1, 1.0)]),
            &players,
            now + Duration::from_millis(100),
        )
        .unwrap();
    store
        .disconnect(1, &[], now + Duration::from_millis(200))
        .unwrap();
    drop(store);
    let mut store = Store::open(&path).unwrap();
    store.seed(&[spawn()]).unwrap();
    let record = store.records.get(&first.id).unwrap();
    assert_eq!(store.records.len(), 1);
    assert_eq!(record.entity.pose.position, [1.0, 0.0, 0.0]);
    assert_eq!(record.entity.owner, None);
    assert!(record.entity.generation > first.generation);
    drop(store);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn capability_and_interest_gate_ownership_and_catalog_rejects_invalid_seeds() {
    let now = Instant::now();
    let mut store = Store::open(Path::new(":memory:")).unwrap();
    store.seed(&[spawn()]).unwrap();
    let mut unsupported = update(vec![]);
    unsupported.capabilities = wire::PEDESTRIANS;
    let state = store
        .exchange(1, unsupported, &[(1, [0.0; 3])], now)
        .unwrap();
    assert_eq!(state.entities[0].owner, None);
    assert!(
        store
            .exchange(2, update(vec![]), &[(2, [1000.0; 3])], now)
            .unwrap()
            .entities
            .is_empty()
    );
    let mut bad = spawn();
    bad.pose.position[0] = f32::NAN;
    assert!(store.seed(&[bad]).is_err());
    assert!(store.seed(&[spawn(), spawn()]).is_err());
    assert_eq!(store.records.len(), 1);
}
#[test]
fn driving_vehicle_and_driver_keep_one_identity_and_change_owners_together() {
    let mut vehicle = spawn();
    vehicle.task = Task::Drive;
    let mut store = Store::open(Path::new(":memory:")).unwrap();
    assert!(store.seed(&[vehicle.clone()]).is_err());
    vehicle.driver_model = Some(0x5678);
    store.seed(&[vehicle.clone()]).unwrap();
    let now = Instant::now();
    let players = [(1, [0.0; 3]), (2, [1.0; 3])];
    let first = store
        .exchange(1, update(vec![]), &players, now)
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(first.driver_model, Some(0x5678));
    assert_eq!(first.owner, Some(1));
    store.exchange(2, update(vec![]), &players, now).unwrap();
    store.disconnect(1, &players[1..], now).unwrap();
    let next = store
        .exchange(2, update(vec![]), &players[1..], now)
        .unwrap()
        .entities
        .remove(0);
    assert_eq!(next.id, first.id);
    assert_eq!(next.driver_model, first.driver_model);
    assert_eq!(next.owner, Some(2));
    assert!(next.generation > first.generation);
    vehicle.driver_model = Some(0x9999);
    assert!(store.seed(&[vehicle]).is_err());
}
#[test]
fn parked_catalogs_remain_compatible_and_cannot_acquire_a_driver() {
    let mut parked = spawn();
    let encoded = serde_json::to_value(&parked).unwrap();
    assert!(encoded.get("driver_model").is_none());
    assert_eq!(serde_json::from_value::<Spawn>(encoded).unwrap(), parked);
    parked.driver_model = Some(0x5678);
    assert!(!parked.valid());
}

#[test]
fn one_peer_simulates_its_visible_population_in_bounded_report_batches() {
    let now = Instant::now();
    let players = [(1, [0.0; 3])];
    let mut store = Store::open(Path::new(":memory:")).unwrap();
    let spawns = (0..=wire::MAX_VISIBLE)
        .map(|index| Spawn {
            key: format!("nearby-{index}"),
            ..spawn()
        })
        .collect::<Vec<_>>();
    store.seed(&spawns).unwrap();
    let first = store.exchange(1, update(vec![]), &players, now).unwrap();
    assert_eq!(first.entities.len(), wire::MAX_VISIBLE);
    assert!(
        first.entities.iter().all(|entity| entity.owner == Some(1)),
        "the packet report limit must not cap simulation ownership"
    );
    assert_eq!(
        store
            .records
            .values()
            .filter(|record| record.entity.owner == Some(1))
            .count(),
        wire::MAX_VISIBLE
    );
    assert_eq!(
        store
            .records
            .values()
            .filter(|record| record.entity.owner.is_none())
            .count(),
        1
    );

    // The title mailbox rotates through all owned entities without enlarging a packet.
    for (batch, entities) in first.entities.chunks(wire::MAX_REPORTS).enumerate() {
        let reports = entities
            .iter()
            .map(|entity| report(entity, 1, 1.0))
            .collect();
        let elapsed = Duration::from_millis(100 * (u64::try_from(batch).unwrap() + 1));
        store
            .exchange(1, update(reports), &players, now + elapsed)
            .unwrap();
    }
    for entity in &first.entities {
        let accepted = &store.records[&entity.id].entity;
        assert_eq!(accepted.pose.position, [1.0, 0.0, 0.0]);
        assert_eq!(accepted.generation, entity.generation);
    }
    let oversized = first
        .entities
        .iter()
        .take(wire::MAX_REPORTS + 1)
        .map(|entity| report(entity, 2, 2.0))
        .collect();
    assert!(matches!(
        store.exchange(
            1,
            update(oversized),
            &players,
            now + Duration::from_millis(400)
        ),
        Err(Error::BadFrame)
    ));
}
