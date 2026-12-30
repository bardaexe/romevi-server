// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The driving tasks: their bounds, their defaults and their place on the map.

use super::*;
use crate::entity::{ENTITY_BASE, MAP_LIMIT};

fn car() -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + 9).unwrap()
}

#[test]
fn a_drive_goes_at_its_speed_or_the_default_within_its_bounds() {
    assert_eq!(
        Task::drive(car(), None),
        Some(Task::Drive {
            vehicle: car(),
            speed: 1200
        })
    );
    assert_eq!(
        Task::drive(car(), Some(MAX_DRIVE_SPEED)).map(|task| task.valid()),
        Some(true)
    );
    for speed in [0.5, 60.5, f32::NAN, f32::INFINITY] {
        assert_eq!(Task::drive(car(), Some(speed)), None, "{speed}");
    }
    // One that came over the wire too fast is no task.
    let fast = Task::Drive {
        vehicle: car(),
        speed: 7000,
    };
    assert!(!fast.valid());
}

#[test]
fn a_drive_to_a_place_stops_within_its_range_on_the_map() {
    let to = [100.0, -200.0, 30.0];
    let Some(task) = Task::drive_to(car(), to, None, None) else {
        panic!("a drive to a place");
    };
    assert_eq!(
        task,
        Task::DriveTo {
            vehicle: car(),
            to: to.map(f32::to_bits),
            speed: 1200,
            stop: 1500,
        }
    );
    assert!(task.valid());
    assert!(Task::drive_to(car(), to, Some(30.0), Some(MIN_STOP_RANGE)).is_some());
    for stop in [4.9, 200.5, f32::NAN] {
        assert_eq!(Task::drive_to(car(), to, None, Some(stop)), None, "{stop}");
    }
    assert_eq!(Task::drive_to(car(), to, Some(61.0), None), None);
    // A point off the map is refused, made here or come over the wire.
    let off = [MAP_LIMIT * 2.0, 0.0, 0.0];
    assert_eq!(Task::drive_to(car(), off, None, None), None);
    let Task::DriveTo { speed, stop, .. } = task else {
        unreachable!("a drive to a place");
    };
    let sent = Task::DriveTo {
        vehicle: car(),
        to: off.map(f32::to_bits),
        speed,
        stop,
    };
    assert!(!sent.valid());
}

#[test]
fn the_driving_tasks_have_their_codes_and_names_and_move_the_ped() {
    let drive = Task::drive(car(), None).unwrap();
    let drive_to = Task::drive_to(car(), [1.0, 2.0, 3.0], None, None).unwrap();
    assert_eq!((drive.code(), drive_to.code()), (12, 13));
    assert_eq!((drive.name(), drive_to.name()), ("drive", "driveTo"));
    assert!(drive.moves() && drive_to.moves());
}
