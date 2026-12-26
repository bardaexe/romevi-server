// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared vehicle's detail in a view: its radio, engine lock, dirt, plate and broken
//! parts.
use super::entities::{read_entity, write_entity};
use super::packed::{Reader, Writer};
use super::tests::car;
use crate::entity::{EntityId, PackedEntity};

/// Every combination of a vehicle's engine lock, dirt and plate (protocol 29), with and without
/// broken parts (protocol 34), read back as written.
#[test]
fn a_vehicle_s_detail_round_trips_in_every_combination() {
    use crate::condition::VehicleCondition;
    use crate::entity::{DIRT_STEPS, Detail, VehicleDetail};
    use crate::plate::Plate;
    let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE) + 1).unwrap();
    let plates = [
        None,
        Some(Plate::new("A").unwrap()),
        Some(Plate::new("        ").unwrap()),
    ];
    let conditions = [
        VehicleCondition::default(),
        VehicleCondition {
            repairs: 1,
            ..Default::default()
        },
        VehicleCondition {
            doors_off: u32::MAX,
            tyres_burst: 0x3F,
            windows_gone: 0xFFF,
            repairs: u8::MAX,
        },
    ];
    let combinations: Vec<_> = plates
        .iter()
        .flat_map(|plate| conditions.map(|condition| (*plate, condition)))
        .collect();
    for radio in [crate::radio::UNKNOWN, crate::radio::OFF] {
        for (emergency, engine_locked) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            for dirt in [None, Some(0), Some(DIRT_STEPS)] {
                for (plate, condition) in combinations.iter().copied() {
                    let vehicle = VehicleDetail {
                        radio,
                        emergency,
                        engine_locked,
                        // Fireproof with the engine lock (protocol 36): every bit is read back.
                        fireproof: engine_locked != emergency,
                        // Held and invincible (protocol 39), each alone and together.
                        frozen: engine_locked,
                        invincible: emergency,
                        // The alarm (protocol 42), in the second byte with how it drives.
                        alarm: dirt.is_some() != engine_locked,
                        // How it drives (protocol 40), with the engine lock.
                        handling: crate::handling::Handling {
                            power: 50 * u8::from(engine_locked),
                            top_speed: -20 * i8::from(engine_locked),
                            grip: -100 * i8::from(engine_locked),
                        },
                        dirt,
                        // What is in its tank (protocol 42), last of all.
                        fuel: dirt.map(|dirt| DIRT_STEPS - dirt),
                        plate,
                        condition,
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

/// A vehicle's detail whose parts are not one is a bad frame: dirt above the
/// most, a plate of no or too many bytes, a plate byte that is not one, broken parts
/// cut short or that name a part there is not.
#[test]
fn a_vehicle_s_detail_that_is_not_one_is_refused() {
    let detail = |tail: &[u8]| {
        let mut bytes = vec![0u8];
        bytes.extend_from_slice(&crate::radio::OFF.to_le_bytes());
        // The second byte of bits is after the first.
        bytes.extend_from_slice(&[&tail[..1], &[0], &tail[1..]].concat());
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
    assert!(read(&[32]).unwrap().fireproof);
    assert!(read(&[64]).unwrap().frozen);
    assert!(read(&[128]).unwrap().invincible);
    for bad in [
        &[16, 0, 0, 0, 0][..],
        &[16, 0x40, 0, 0, 0, 0],
        &[16, 0, 0x40, 0, 0, 0],
        &[16, 0, 0, 0, 0x10, 0],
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

/// How a vehicle drives is after its broken parts; past its limits, or behind an unknown bit, it is a bad frame.
#[test]
fn how_a_vehicle_drives_is_read_back_and_kept_in_its_limits() {
    let read = |tail: &[u8]| {
        let mut bytes = vec![0u8];
        bytes.extend_from_slice(&crate::radio::OFF.to_le_bytes());
        bytes.extend_from_slice(tail);
        let mut entity = car(1.0);
        super::entities::read_detail(&mut Reader::new(&bytes), &mut entity)
            .map(|()| entity.detail.vehicle_detail().handling)
    };
    let slower = crate::handling::Handling {
        power: 200,
        top_speed: -90,
        grip: 100,
    };
    assert_eq!(read(&[0, 1, 200, -90i8 as u8, 100]).unwrap(), slower);
    for bad in [
        &[0, 8][..],
        &[0, 0x80],
        &[0, 1, 50, 0],
        &[0, 1, 201, 0, 0],
        &[0, 1, 0, -91i8 as u8, 0],
        &[0, 1, 0, 0, 101],
    ] {
        assert!(read(bad).is_err(), "{bad:?}");
    }
}

/// What is in a tank (protocol 42) is last; more than a full tank, or none where one was said, is
/// a bad frame.
#[test]
fn a_vehicle_s_tank_is_read_back_and_never_more_than_full() {
    use crate::entity::FUEL_STEPS;
    let read = |tail: &[u8]| {
        let mut bytes = vec![0u8];
        bytes.extend_from_slice(&crate::radio::OFF.to_le_bytes());
        bytes.extend_from_slice(tail);
        let mut entity = car(1.0);
        super::entities::read_detail(&mut Reader::new(&bytes), &mut entity)
            .map(|()| entity.detail.vehicle_detail().fuel)
    };
    assert_eq!(read(&[0, 0]).unwrap(), None);
    assert_eq!(read(&[0, 4, 0]).unwrap(), Some(0));
    assert_eq!(
        read(&[0, 5, 50, 0, 0, FUEL_STEPS]).unwrap(),
        Some(FUEL_STEPS)
    );
    assert!(read(&[0, 4, FUEL_STEPS + 1]).is_err());
    assert!(read(&[0, 4]).is_err());
}

/// A sounding alarm is one bit of the second byte (protocol 42), alone or with how it drives;
/// the bits after it are still a bad frame.
#[test]
fn a_vehicle_s_alarm_is_a_bit_of_its_second_byte() {
    let read = |tail: &[u8]| {
        let mut bytes = vec![0u8];
        bytes.extend_from_slice(&crate::radio::OFF.to_le_bytes());
        bytes.extend_from_slice(tail);
        let mut entity = car(1.0);
        super::entities::read_detail(&mut Reader::new(&bytes), &mut entity)
            .map(|()| entity.detail.vehicle_detail())
    };
    let alone = read(&[0, 2]).unwrap();
    assert!(alone.alarm);
    assert_eq!(alone.handling, crate::handling::Handling::default());
    let with_handling = read(&[0, 3, 200, 0, 0]).unwrap();
    assert!(with_handling.alarm && with_handling.handling.power == 200);
    assert!(!read(&[0, 0]).unwrap().alarm);
    for unknown in [8u8, 0x10, 0x40, 0x80] {
        assert!(read(&[0, 2 | unknown]).is_err(), "{unknown:#x}");
    }
    // An alarm alone is something decided: the vehicle has a detail.
    let sounding = crate::entity::VehicleDetail {
        alarm: true,
        ..Default::default()
    };
    assert_ne!(
        crate::entity::Detail::vehicle(sounding),
        crate::entity::Detail::None
    );
}
