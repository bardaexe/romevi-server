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
            doors_off: 0x3F,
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
                        // Held and invincible (protocol 40), each alone and together.
                        frozen: engine_locked,
                        invincible: emergency,
                        dirt,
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
