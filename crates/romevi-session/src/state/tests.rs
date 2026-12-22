// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::delta::{read_sample, write_sample};
use super::entities::{read_entity, varint_len, write_entity};
use super::packed::{Reader, Writer};
use super::*;
use crate::entity::{EntityId, PackedBody, PackedEntity, Report};
use crate::{Action, Combat, Gait, PlayerId, Ride, Transform};

use crate::{DRIVER, action};

/// A pose with every part present: sprinting while aiming from a car's driver's seat.
fn full() -> Transform {
    Transform::new([1.0, -2.5, 30.25], 1.0)
        .unwrap()
        .with_action(Action {
            velocity: [4.2, -0.75, 0.5],
            gait: Gait::Sprint,
            flags: action::AIMING | action::SHOOTING | action::IN_VEHICLE,
        })
        .unwrap()
        .with_model(0x6B13_B6B4_3F95_9856)
        .with_ride(Some(Ride {
            model: 0x0000_00A1_B2C3_D4E5,
            seat: DRIVER,
            position: [212.25, -87.5, 14.75],
            rotation: [0.5, -2.25, 179.0],
            velocity: [18.5, -6.25, 0.25],
        }))
        .unwrap()
        .with_combat(Some(Combat {
            weapon: 0x1B06_D571,
            health: 160,
            max_health: 200,
            aim: Some([40.5, -12.25, 31.0]),
        }))
        .unwrap()
}

#[test]
fn a_sample_survives_packing_within_its_quantum() {
    let pose = full();
    let back = Packed::pack(pose).unpack().unwrap();
    assert_eq!(back.position(), pose.position());
    assert!((back.heading() - pose.heading()).abs() < 1e-3);
    assert_eq!(back.action().gait, Gait::Sprint);
    assert_eq!(back.action().flags, pose.action().flags);
    assert!((back.action().velocity[0] - 4.2).abs() < 0.01);
    assert_eq!(back.ride().unwrap().rotation, [0.5, -2.25, 179.0]);
    assert_eq!(back.combat(), pose.combat());
    assert_eq!(back.model(), pose.model());
    // Packing what was unpacked changes nothing: both ends keep the same baseline.
    assert_eq!(Packed::pack(back), Packed::pack(pose));
    // Headings come back in (-π, π].
    let west = Transform::new([0.0; 3], -3.0).unwrap();
    assert!((Packed::pack(west).unpack().unwrap().heading() + 3.0).abs() < 1e-3);
}

#[test]
fn crouching_travels_and_flags_past_it_are_dropped() {
    let beyond = action::KNOWN + 1;
    let crouched = Transform::new([0.0; 3], 0.0)
        .unwrap()
        .with_action(Action {
            flags: action::CROUCHING | beyond,
            ..Action::default()
        })
        .unwrap();
    let back = Packed::pack(crouched).unpack().unwrap();
    assert_eq!(back.action().flags, action::CROUCHING);
}

#[test]
fn a_player_at_rest_costs_two_bytes_and_a_change_only_its_part() {
    let id = PlayerId::new(3);
    let still = Packed::pack(full());
    let mut moved = still;
    moved.position[0] = 2.0f32.to_bits();
    let first = View {
        number: 1,
        time: 100,
        base: 0,
        ack: 0,
        revision: 4,
        epoch: 0,
        players: vec![(id, Some(still))],
        entities: vec![],
    };
    let full_bytes = first.encode(None);
    let keep = first.seen(None);
    let second = View {
        number: 2,
        time: 150,
        base: 1,
        players: vec![(id, Some(still))],
        ..first.clone()
    };
    let resting = second.encode(Some(&keep));
    // The header, then the player's id and an empty mask, then no entities.
    assert_eq!(resting.len(), 34 + 2 + 2);
    assert_eq!(full_bytes.len(), 34 + MAX_ENTRY - 9 + 2);
    let third = View {
        number: 3,
        players: vec![(id, Some(moved))],
        ..second.clone()
    };
    let moving = third.encode(Some(&keep));
    assert_eq!(moving.len(), resting.len() + 12);
    let lookup = |number: u32| (number == 1).then(|| keep.clone());
    assert_eq!(View::decode(&full_bytes, lookup).unwrap(), first);
    assert_eq!(View::decode(&resting, lookup).unwrap(), second);
    assert_eq!(View::decode(&moving, lookup).unwrap(), third);
    // Without the baseline a delta cannot be read.
    assert!(View::decode(&moving, |_| None).is_err());
}

fn car(x: f32) -> PackedEntity {
    PackedEntity {
        kind: crate::entity::Kind::Vehicle.code(),
        model: 0x1234_5678_9ABC,
        body: PackedBody::pack(&crate::entity::Body::at([x, 2.0, 3.0], 90.0)).unwrap(),
        simulator: 4,
        generation: 2,
        seats: vec![(DRIVER, 4), (0, 7)],
        detail: crate::entity::Detail::None,
    }
}

#[test]
fn an_entity_at_rest_costs_nothing_and_a_change_only_its_part() {
    let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE) + 1).unwrap();
    let first = View {
        number: 1,
        time: 0,
        base: 0,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![],
        entities: vec![(id, Some(car(1.0)))],
    };
    let full_bytes = first.encode(None);
    let known = first.seen(None);
    assert_eq!(known.entities.get(&id), Some(&car(1.0)));
    // At rest: not even listed.
    let still = View {
        number: 2,
        base: 1,
        entities: vec![(id, Some(car(1.0)))],
        ..first.clone()
    };
    let still_bytes = still.encode(Some(&known));
    assert_eq!(still_bytes.len(), 34 + 2);
    // Moved: its id, a mask and the position.
    let moved = View {
        number: 3,
        base: 1,
        entities: vec![(id, Some(car(5.0)))],
        ..first.clone()
    };
    let moved_bytes = moved.encode(Some(&known));
    assert_eq!(moved_bytes.len(), 34 + 2 + 3 + 1 + 12);
    // Removed: its id and a mask.
    let gone = View {
        number: 4,
        base: 1,
        entities: vec![(id, None)],
        ..first.clone()
    };
    let gone_bytes = gone.encode(Some(&known));
    assert_eq!(gone_bytes.len(), 34 + 2 + 3 + 1);
    let lookup = |number: u32| (number == 1).then(|| known.clone());
    assert_eq!(View::decode(&full_bytes, lookup).unwrap(), first);
    let read = View::decode(&moved_bytes, lookup).unwrap();
    assert_eq!(read.seen(Some(&known)).entities[&id], car(5.0));
    let read = View::decode(&gone_bytes, lookup).unwrap();
    assert!(read.seen(Some(&known)).entities.is_empty());
    assert!(
        View::decode(&still_bytes, lookup)
            .unwrap()
            .entities
            .is_empty()
    );
    // A delta without its baseline, or a full view without the whole entity, is refused.
    assert!(View::decode(&moved_bytes, |_| None).is_err());
    let mut out = Writer::default();
    write_entity(&mut out, id, Some(&car(5.0)), Some(&car(1.0)));
    assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
    // An entity id must be one: a player's id is not.
    let mut bad = Writer::default();
    bad.varint(5);
    bad.u8(entity_part::REMOVED);
    assert!(read_entity(&mut Reader::new(&bad.0), None).is_err());
    // A radio tuned: its detail alone (seats, the station and the flags), read back as it was.
    let tuned = PackedEntity {
        detail: crate::entity::Detail::vehicle(crate::entity::VehicleDetail {
            radio: crate::radio::SERVER,
            ..Default::default()
        }),
        ..car(1.0)
    };
    let mut out = Writer::default();
    write_entity(&mut out, id, Some(&tuned), Some(&car(1.0)));
    // The id, the mask, the seats' count, two seats, the station and the byte of parts.
    assert_eq!(out.0.len(), 3 + 1 + 1 + 2 * 2 + 4 + 1);
    let (_, back) = read_entity(&mut Reader::new(&out.0), Some(&car(1.0))).unwrap();
    assert_eq!(back, Some(tuned.clone()));
    // An emergency vehicle with nothing tuned: its flag alone, read back as it was.
    let emergency = PackedEntity {
        detail: crate::entity::Detail::vehicle(crate::entity::VehicleDetail {
            emergency: true,
            ..Default::default()
        }),
        ..car(1.0)
    };
    assert_ne!(emergency.detail, crate::entity::Detail::None);
    let mut out = Writer::default();
    write_entity(&mut out, id, Some(&emergency), Some(&car(1.0)));
    let (_, back) = read_entity(&mut Reader::new(&out.0), Some(&car(1.0))).unwrap();
    assert_eq!(back, Some(emergency.clone()));
    // A flag this protocol does not know is not a detail.
    let last = out.0.len() - 1;
    out.0[last] = 0x80;
    assert!(read_entity(&mut Reader::new(&out.0), Some(&car(1.0))).is_err());
    // Back to nothing known: no detail at all, as before.
    let mut out = Writer::default();
    write_entity(&mut out, id, Some(&car(1.0)), Some(&tuned));
    let (_, back) = read_entity(&mut Reader::new(&out.0), Some(&tuned)).unwrap();
    assert_eq!(back, Some(car(1.0)));
    // A ped or an object never has a vehicle's detail.
    assert!(
        !crate::entity::Detail::vehicle(crate::entity::VehicleDetail {
            radio: crate::radio::OFF,
            ..Default::default()
        })
        .fits(crate::entity::Kind::Ped)
    );
    // A seat taken twice is not a state.
    let twice = PackedEntity {
        seats: vec![(DRIVER, 4), (DRIVER, 7)],
        ..car(1.0)
    };
    let mut out = Writer::default();
    write_entity(&mut out, id, Some(&twice), None);
    assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
}

#[test]
fn an_entry_s_counted_size_is_what_is_written() {
    use crate::entity::Task;
    let written = |id: EntityId, entity: Option<&PackedEntity>, base: Option<&PackedEntity>| {
        let mut out = Writer::default();
        write_entity(&mut out, id, entity, base);
        out.0.len()
    };
    let base = car(1.0);
    let mut changes = vec![
        car(1.0),
        car(5.0),
        PackedEntity {
            simulator: 300,
            generation: 70_000,
            ..car(5.0)
        },
        PackedEntity {
            model: 9,
            kind: crate::entity::Kind::Ped.code(),
            ..car(1.0)
        },
        PackedEntity {
            seats: vec![(DRIVER, 1 << 40)],
            ..car(1.0)
        },
        PackedEntity {
            detail: crate::entity::Detail::vehicle(crate::entity::VehicleDetail {
                radio: crate::radio::OFF,
                ..Default::default()
            }),
            ..car(1.0)
        },
        PackedEntity {
            body: PackedBody::pack(&crate::entity::Body {
                velocity: [3.0, 0.0, 0.0],
                engine: 10.0,
                ..crate::entity::Body::at([1.0, 2.0, 3.0], 10.0)
            })
            .unwrap(),
            ..car(1.0)
        },
        ped(Task::Wander),
        ped(Task::Animation {
            dictionary: "amb@world".into(),
            name: "idle".into(),
            flags: 1,
            duration: -1,
            ai_flags: 0,
            ik_flags: 0,
            blend_in_ms: 125,
            blend_out_ms: 125,
        }),
    ];
    changes.push(PackedEntity {
        simulator: 0,
        ..ped(Task::Stand)
    });
    for raw in [u64::from(crate::entity::ENTITY_BASE), u64::from(u32::MAX)] {
        let id = EntityId::new(raw).unwrap();
        assert_eq!(entity_entry_size(id, None, None), written(id, None, None));
        for entity in &changes {
            for base in [None, Some(&base), Some(&changes[6])] {
                assert_eq!(
                    entity_entry_size(id, Some(entity), base),
                    written(id, Some(entity), base),
                    "{entity:?} against {base:?}"
                );
            }
        }
    }
    assert_eq!(
        entity_entry_size(
            EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap(),
            Some(&base),
            Some(&base)
        ),
        0
    );
    for v in [
        0,
        1,
        127,
        128,
        16_383,
        16_384,
        u64::from(u32::MAX),
        u64::MAX,
    ] {
        let mut out = Writer::default();
        out.varint(v);
        assert_eq!(varint_len(v), out.0.len(), "{v}");
    }
}

fn ped(task: crate::entity::Task) -> PackedEntity {
    use crate::entity::{Body, Detail, Kind, PedDetail, ped_flag};
    PackedEntity {
        kind: Kind::Ped.code(),
        model: 0x0B88_1AEE,
        body: PackedBody::pack(&Body {
            engine: 200.0,
            body: 50.0,
            ..Body::at([10.0, 2.0, 3.0], 45.0)
        })
        .unwrap(),
        simulator: 4,
        generation: 1,
        seats: vec![],
        detail: Detail::Ped(PedDetail {
            weapon: 0x1B06_D571,
            group: 0x8A1F_00C1,
            max_health: 200,
            flags: ped_flag::INVINCIBLE,
            task,
            task_number: 3,
        }),
    }
}

#[test]
fn peds_and_objects_carry_their_detail_and_a_change_of_task_costs_only_the_detail() {
    use crate::entity::{Detail, Kind, ObjectDetail, Role, Task, object_flag};
    let base = u64::from(crate::entity::ENTITY_BASE);
    let (guard, door) = (
        EntityId::new(base + 1).unwrap(),
        EntityId::new(base + 2).unwrap(),
    );
    let door_state = |flags| PackedEntity {
        kind: Kind::Object.code(),
        model: 0x1234,
        body: PackedBody::pack(&crate::entity::Body::at([1.0, 1.0, 1.0], 0.0)).unwrap(),
        simulator: 0,
        generation: 1,
        seats: vec![],
        detail: Detail::Object(ObjectDetail {
            role: Role::Door,
            flags,
            door: 0xD00D,
        }),
    };
    let tasks = [
        Task::Stand,
        Task::Wander,
        Task::go_to([5.0, -6.0, 7.0], 2.0).unwrap(),
        Task::follow(3, [1.0, 0.0, 0.0], 1.5).unwrap(),
        Task::EnterVehicle {
            vehicle: EntityId::new(base + 9).unwrap(),
            seat: DRIVER,
        },
        Task::LeaveVehicle {
            vehicle: EntityId::new(base + 9).unwrap(),
        },
        Task::Animation {
            dictionary: "amb@world_human_guard_patrol@male@base".into(),
            name: "base".into(),
            flags: 1,
            duration: -1,
            ai_flags: 1,
            ik_flags: 0x8000,
            blend_in_ms: 250,
            blend_out_ms: 500,
        },
        Task::Combat { target: base + 5 },
        Task::turn(-90.0).unwrap(),
        Task::Ride { player: 4 },
    ];
    for task in tasks {
        let first = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![],
            entities: vec![
                (guard, Some(ped(task.clone()))),
                (door, Some(door_state(object_flag::LOCKED))),
            ],
        };
        let bytes = first.encode(None);
        assert!(bytes.len() < datagram_room(), "{}", bytes.len());
        assert_eq!(View::decode(&bytes, |_| None).unwrap(), first, "{task:?}");
    }
    // One of the streets' own (phase 5) says so in its kind byte, and reads as a ped.
    let walker = PackedEntity {
        kind: Kind::Ped.code() | crate::entity::STREET,
        ..ped(Task::Wander)
    };
    let street = View {
        number: 1,
        time: 0,
        base: 0,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![],
        entities: vec![(guard, Some(walker.clone()))],
    };
    let read = View::decode(&street.encode(None), |_| None).unwrap();
    assert_eq!(read, street);
    let shared = crate::entity::Shared::read(guard, &walker).unwrap();
    assert!(shared.street && shared.kind == Kind::Ped);
    assert!(
        !crate::entity::Shared::read(guard, &ped(Task::Wander))
            .unwrap()
            .street
    );
    // Known, then told to stand still and unlocked: only the details travel.
    let known = View {
        number: 1,
        time: 0,
        base: 0,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![],
        entities: vec![
            (guard, Some(ped(Task::Wander))),
            (door, Some(door_state(object_flag::LOCKED))),
        ],
    }
    .seen(None);
    let mut stand = ped(Task::Stand);
    if let Detail::Ped(detail) = &mut stand.detail {
        detail.task_number = 4;
    }
    let next = View {
        number: 2,
        time: 0,
        base: 1,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![],
        entities: vec![(guard, Some(stand)), (door, Some(door_state(0)))],
    };
    let bytes = next.encode(Some(&known));
    let header = 34 + 2;
    let ped_entry = 3 + 1 + (4 + 4 + 2 + 1 + 2 + 1);
    let door_entry = 3 + 1 + 2 + 4;
    assert_eq!(bytes.len(), header + ped_entry + door_entry);
    let read = View::decode(&bytes, |n| (n == 1).then(|| known.clone())).unwrap();
    assert_eq!(read, next);
    // An animation without a dictionary, or a task code no one knows, is not a task.
    let mut out = Writer::default();
    write_entity(
        &mut out,
        guard,
        Some(&ped(Task::Animation {
            dictionary: String::new(),
            name: "x".into(),
            flags: 0,
            duration: 0,
            ai_flags: 0,
            ik_flags: 0,
            blend_in_ms: 125,
            blend_out_ms: 125,
        })),
        None,
    );
    assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
    let mut out = Writer::default();
    write_entity(&mut out, guard, Some(&ped(Task::Wander)), None);
    let last = out.0.len() - 1;
    out.0[last] = 99;
    assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
    // A detail that is not its kind's is refused.
    assert!(
        crate::entity::Shared::read(
            guard,
            &PackedEntity {
                detail: ped(Task::Stand).detail,
                ..car(1.0)
            }
        )
        .is_err()
    );
}

fn datagram_room() -> usize {
    crate::datagram::CHUNK
}

#[test]
fn a_sync_carries_the_game_s_sample_and_its_acknowledgements() {
    let sample = Packed::pack(full());
    let sync = Sync {
        epoch: 2,
        sequence: 9,
        ack: 40,
        base: 8,
        sample: Some(sample),
        reports: vec![],
    };
    let bytes = sync.encode(Some(&sample));
    assert_eq!(bytes.len(), 1 + 8 + 4 + 4 + 4 + 1 + 1);
    assert_eq!(
        Sync::decode(&bytes, |n| (n == 8).then_some(sample)).unwrap(),
        sync
    );
    let gone = Sync {
        sample: None,
        base: 0,
        ..sync.clone()
    };
    assert_eq!(Sync::decode(&gone.encode(None), |_| None).unwrap(), gone);
    // The entities it simulates, in full.
    let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap();
    let driving = Sync {
        reports: vec![Report {
            id,
            generation: 300,
            body: car(1.0).body,
        }],
        ..gone.clone()
    };
    let bytes = driving.encode(None);
    assert!(bytes.len() <= 1 + 8 + 12 + 1 + 1 + MAX_REPORT_BYTES);
    assert_eq!(Sync::decode(&bytes, |_| None).unwrap(), driving);
    let twice = Sync {
        reports: vec![driving.reports[0], driving.reports[0]],
        ..driving.clone()
    };
    assert!(Sync::decode(&twice.encode(None), |_| None).is_err());
}

#[test]
fn malformed_bytes_are_refused() {
    let sample = Packed::pack(full());
    let bytes = Sync {
        epoch: 1,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(sample),
        reports: vec![],
    }
    .encode(None);
    for cut in 0..bytes.len() {
        assert!(Sync::decode(&bytes[..cut], |_| None).is_err(), "{cut}");
    }
    let mut long = bytes.clone();
    long.push(0);
    assert!(Sync::decode(&long, |_| None).is_err());
    // A non-finite position or an unknown gait is not a pose.
    let mut nan = sample;
    nan.position[0] = f32::NAN.to_bits();
    let mut out = Writer::default();
    write_sample(&mut out, Some(&nan), None);
    assert!(read_sample(&mut Reader::new(&out.0), None).is_err());
    let mut gait = sample;
    gait.gait = 9;
    let mut out = Writer::default();
    write_sample(&mut out, Some(&gait), None);
    assert!(read_sample(&mut Reader::new(&out.0), None).is_err());
    // A view may not list a player twice.
    let id = PlayerId::new(5);
    let twice = View {
        number: 1,
        time: 0,
        base: 0,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![(id, None), (id, None)],
        entities: vec![],
    }
    .encode(None);
    assert!(View::decode(&twice, |_| None).is_err());
    // Nor an entity twice.
    let car_id = EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap();
    let twice = View {
        number: 1,
        time: 0,
        base: 0,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![],
        entities: vec![(car_id, Some(car(1.0))), (car_id, None)],
    }
    .encode(None);
    assert!(View::decode(&twice, |_| None).is_err());
}

#[test]
fn baselines_keep_the_last_ones() {
    let mut kept = Baselines::default();
    for n in 1..=40u32 {
        kept.keep(n, n * 2);
    }
    assert_eq!(kept.get(40), Some(80));
    assert_eq!(kept.get(9), Some(18));
    assert_eq!(kept.get(8), None);
    assert_eq!(kept.latest(), Some(&(40, 80)));
}

/// SplitMix64's step and mixing constants (Steele, Lea and Flood, "Fast splittable
/// pseudorandom number generators", 2014).
const SPLITMIX_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX_MIX_FIRST: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX_MIX_SECOND: u64 = 0x94D0_49BB_1331_11EB;
/// The seed of the random views: any fixed number.
const RANDOM_VIEWS_SEED: u64 = 0x0005_E551_0115;
/// Random coordinates lie within this many metres of the origin, in centimetres.
const COORDINATE_REACH_CM: u64 = 40_000;
/// Centimetres in a metre.
const CENTIMETRES_PER_METRE: f32 = 100.0;
/// Random headings are whole thousandths of a turn either way.
const HEADING_STEPS: u64 = 1000;
/// The most players a random view lists beyond what one view carries.
const PLAYERS_PAST_LIMIT: u64 = 8;
/// Random player ids are below this.
const RANDOM_PLAYERS: u64 = 90;
/// The most entities a random view carries, and how many entity ids they share.
const RANDOM_ENTITIES: u64 = 40;
const RANDOM_ENTITY_IDS: u64 = 30;
/// One in this many random players has no pose, and one in this many entities is forgotten.
const ONE_IN_WITHOUT_POSE: u64 = 4;
const ONE_IN_FORGOTTEN: u64 = 5;
/// Random cars stand at one of this many places, so many match their baseline.
const CAR_PLACES: u64 = 4;
/// One in this many random views is sent in full rather than as a delta.
const ONE_IN_FULL: u64 = 3;
/// Random epochs are below this.
const RANDOM_EPOCHS: u64 = 3;

/// A seeded generator of test values (SplitMix64): the same numbers on every run, no clock.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(SPLITMIX_GAMMA);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(SPLITMIX_MIX_FIRST);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(SPLITMIX_MIX_SECOND);
        mixed ^ (mixed >> 31)
    }

    /// A number in `0..below`.
    fn below(&mut self, below: u64) -> u64 {
        self.next() % below
    }

    /// One time in `one_in`.
    fn one_in(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }

    /// A coordinate within [`COORDINATE_REACH_CM`] of the origin.
    fn coordinate(&mut self) -> f32 {
        let centimetres = self.below(2 * COORDINATE_REACH_CM + 1) as f32;
        (centimetres - COORDINATE_REACH_CM as f32) / CENTIMETRES_PER_METRE
    }

    /// A heading within one turn either way.
    fn heading(&mut self) -> f32 {
        let steps = self.below(2 * HEADING_STEPS + 1) as f32;
        (steps / HEADING_STEPS as f32 - 1.0) * std::f32::consts::TAU
    }
}

/// [`View::encode`] as it was before the players' part and the entities were written in two
/// steps: kept to prove the bytes equal.
fn encode_whole_reference(view: &View, base: Option<&Seen>) -> Vec<u8> {
    let mut out = Writer::default();
    out.u8(sync::VIEW_TAG);
    out.u32(view.number);
    out.u32(view.time);
    out.u32(if base.is_some() { view.base } else { 0 });
    out.u32(view.ack);
    out.u64(view.revision);
    out.u64(view.epoch);
    out.u8(view.players.len().min(MAX_VIEW) as u8);
    for (id, sample) in view.players.iter().take(MAX_VIEW) {
        out.varint(id.get());
        let before = base
            .and_then(|base| base.players.get(id))
            .and_then(Option::as_ref);
        write_sample(&mut out, sample.as_ref(), before);
    }
    let count_at = out.0.len();
    out.u16(0);
    let mut count = 0u16;
    for (id, entity) in view.entities.iter().take(MAX_VIEW_ENTITIES) {
        let before = base.and_then(|base| base.entities.get(id));
        let length = out.0.len();
        write_entity(&mut out, *id, entity.as_ref(), before);
        if out.0.len() > length {
            count += 1;
        }
    }
    out.0[count_at..count_at + 2].copy_from_slice(&count.to_le_bytes());
    out.0
}

/// A view of random players and entities: more players than a view lists at times, and many
/// entities as their baseline had them.
fn random_view(random: &mut Seeded, number: u32) -> View {
    let players = (0..random.below(MAX_VIEW as u64 + PLAYERS_PAST_LIMIT))
        .map(|_| {
            let pose = (!random.one_in(ONE_IN_WITHOUT_POSE)).then(|| {
                let at = [
                    random.coordinate(),
                    random.coordinate(),
                    random.coordinate(),
                ];
                Packed::pack(Transform::new(at, random.heading()).unwrap())
            });
            (PlayerId::new(1 + random.below(RANDOM_PLAYERS)), pose)
        })
        .collect();
    let entities = (0..random.below(RANDOM_ENTITIES))
        .map(|_| {
            let offset = random.below(RANDOM_ENTITY_IDS);
            let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE) + offset).unwrap();
            let state =
                (!random.one_in(ONE_IN_FORGOTTEN)).then(|| car(random.below(CAR_PLACES) as f32));
            (id, state)
        })
        .collect();
    View {
        number,
        time: random.next() as u32,
        base: number.saturating_sub(1),
        ack: random.next() as u32,
        revision: random.next(),
        epoch: random.below(RANDOM_EPOCHS),
        players,
        entities,
    }
}

#[test]
fn a_view_written_in_two_steps_is_byte_equal_to_the_old_encoding() {
    /// Views encoded; each against the last as its baseline, or in full.
    const VIEWS: u32 = 2000;
    let mut random = Seeded(RANDOM_VIEWS_SEED);
    let mut known: Option<Seen> = None;
    for number in 1..=VIEWS {
        let view = random_view(&mut random, number);
        let full = random.one_in(ONE_IN_FULL);
        let base = known.as_ref().filter(|_| !full);
        let mut two_steps = view.encode_players(base);
        view.append_entities(&mut two_steps, base);
        let whole = encode_whole_reference(&view, base);
        assert_eq!(two_steps, whole, "view {number}");
        assert_eq!(view.encode(base), whole, "view {number}");
        known = Some(view.seen(base));
    }
}

#[test]
fn a_turn_is_kept_within_a_whole_turn_and_a_ride_is_with_a_player() {
    use crate::entity::{ENTITY_BASE, Task};
    let Some(Task::Turn { heading }) = Task::turn(-90.0) else {
        panic!("a turn");
    };
    assert_eq!(f32::from_bits(heading), 270.0);
    assert_eq!(Task::turn(f32::NAN), None);
    assert!(Task::Ride { player: 3 }.valid());
    assert!(!Task::Ride { player: 0 }.valid());
    assert!(
        !Task::Ride {
            player: u64::from(ENTITY_BASE)
        }
        .valid()
    );
    assert!(Task::Ride { player: 3 }.moves() && Task::Wander.moves());
    assert!(!Task::Stand.moves() && !Task::turn(0.0).unwrap().moves());
}

/// Every combination of a vehicle's engine lock, dirt and plate (protocol 29), read back as
/// written.
#[test]
fn a_vehicle_s_detail_round_trips_in_every_combination() {
    use crate::entity::{DIRT_STEPS, Detail, VehicleDetail};
    use crate::plate::Plate;
    let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE) + 1).unwrap();
    let plates = [
        None,
        Some(Plate::new("A").unwrap()),
        Some(Plate::new("        ").unwrap()),
    ];
    for radio in [crate::radio::UNKNOWN, crate::radio::OFF] {
        for (emergency, engine_locked) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            for dirt in [None, Some(0), Some(DIRT_STEPS)] {
                for plate in plates {
                    let vehicle = VehicleDetail {
                        radio,
                        emergency,
                        engine_locked,
                        dirt,
                        plate,
                    };
                    let entity = PackedEntity {
                        detail: Detail::vehicle(vehicle),
                        ..car(1.0)
                    };
                    let mut out = Writer::default();
                    write_entity(&mut out, id, Some(&entity), None);
                    let (_, back) = read_entity(&mut Reader::new(&out.0), None).unwrap();
                    assert_eq!(back.unwrap().detail.vehicle_detail(), vehicle);
                    // Nothing decided is no detail at all.
                    assert_eq!(
                        entity.detail == Detail::None,
                        vehicle == VehicleDetail::default()
                    );
                }
            }
        }
    }
    assert_eq!(crate::entity::dirt_steps(0.5), 100);
    assert_eq!(crate::entity::dirt_steps(1.7), DIRT_STEPS);
    assert_eq!(crate::entity::dirt_steps(-1.0), 0);
    assert_eq!(crate::entity::dirt_steps(f32::NAN), 0);
    assert_eq!(crate::entity::dirt_steps(0.0024), 0);
    assert_eq!(crate::entity::dirt_steps(0.0026), 1);
    assert_eq!(crate::entity::dirt_level(100), 0.5);
    assert_eq!(crate::entity::dirt_level(u8::MAX), 1.0);
}

/// A vehicle's detail whose parts are not one is a bad frame: an unknown bit, dirt above the
/// most, a plate of no or too many bytes, a plate byte that is not one.
#[test]
fn a_vehicle_s_detail_that_is_not_one_is_refused() {
    let detail = |tail: &[u8]| {
        let mut bytes = vec![0u8];
        bytes.extend_from_slice(&crate::radio::OFF.to_le_bytes());
        bytes.extend_from_slice(tail);
        bytes
    };
    let read = |tail: &[u8]| {
        let mut entity = car(1.0);
        super::entities::read_detail(&mut Reader::new(&detail(tail)), &mut entity)
            .map(|()| entity.detail.vehicle_detail())
    };
    assert!(read(&[0]).is_ok());
    assert!(read(&[1]).unwrap().emergency);
    assert!(read(&[2]).unwrap().engine_locked);
    assert!(read(&[4, 200]).is_ok());
    assert_eq!(
        read(&[8, 2, b'A', b'B']).unwrap().plate.unwrap().as_str(),
        "AB"
    );
    for bad in [
        &[16][..],
        &[4, 201],
        &[4],
        &[8, 0],
        &[8, 9, b'A', b'A', b'A', b'A', b'A', b'A', b'A', b'A', b'A'],
        &[8, 2, b'a', b'B'],
        &[8, 2, b'A', 0],
        &[8, 2, b'A', 0x7F],
        &[8, 3, b'A', b'B'],
    ] {
        assert!(read(bad).is_err(), "{bad:?}");
    }
}
