// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Controls;
use super::calls::forced_in;
use super::sites::{self, Value, component, key64};

#[test]
fn a_value_is_laid_out_as_the_store_reads_it() {
    assert_eq!(std::mem::size_of::<Value>(), 16);
    assert_eq!(std::mem::align_of::<Value>(), 16);
    let value = Value::float(0.5);
    assert_eq!((value.value, value.kind), (0.5, 0));
    assert_eq!(key64(0x74D5_E091), 0x74D5_E091_0000_0000);
}

#[test]
fn only_motor_vehicles_of_the_road_are_driven() {
    // Cars and quads (0, 2) and motorbikes (7), of a road class.
    for model_type in [0, 2, 7] {
        assert!(sites::on_the_road(model_type, 0));
        assert!(sites::on_the_road(model_type, 6));
        assert!(!sites::on_the_road(model_type, 7), "{model_type}");
    }
    // Planes, helicopters, blimps, boats, bicycles, trains.
    for model_type in [1, 5, 6, 8, 9, 10, 11, 12, 13, 14] {
        assert!(!sites::on_the_road(model_type, 0), "{model_type}");
    }
}

#[test]
fn every_function_is_its_own_and_checked_whole() {
    let mut offsets: Vec<u64> = sites::ALL.iter().map(|(offset, _)| *offset).collect();
    offsets.sort_unstable();
    offsets.dedup();
    assert_eq!(offsets.len(), sites::ALL.len());
    assert!(
        sites::ALL
            .iter()
            .all(|(_, bytes)| bytes.iter().any(|b| *b != 0))
    );
}

#[test]
fn controls_are_kept_in_range_and_given_in_the_keys_order() {
    let wild = Controls {
        steering: -3.0,
        throttle: f32::NAN,
        brake: 2.0,
        handbrake: true,
    };
    assert_eq!(wild.clamped().values(), [-1.0, 0.0, 1.0, 1.0]);
    let calm = Controls {
        steering: 0.25,
        throttle: -0.5,
        brake: 0.0,
        handbrake: false,
    };
    assert_eq!(calm.clamped(), calm);
    assert_eq!(calm.values(), [0.25, -0.5, 0.0, 0.0]);
}

/// A waiting write: its key, value, type and flags.
fn entry(key: u32, value: f32, kind: u32, flags: u32) -> Vec<u8> {
    let mut bytes = key64(key).to_le_bytes().to_vec();
    bytes.extend_from_slice(&value.to_le_bytes());
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.extend_from_slice(&flags.to_le_bytes());
    bytes.resize(component::WAITING_SIZE, 0);
    bytes
}

#[test]
fn only_our_own_forced_float_write_is_given_a_newer_value() {
    let mut entries = entry(sites::THROTTLE_KEY, 0.2, 0, sites::FORCED);
    // The AI's write of the steering (not forced), then a forced one of another type, then ours.
    entries.extend(entry(sites::STEERING_KEY, 0.1, 0, 0));
    entries.extend(entry(sites::STEERING_KEY, 0.1, 1, sites::FORCED));
    entries.extend(entry(sites::STEERING_KEY, 0.3, 0, sites::FORCED));
    let size = component::WAITING_SIZE;
    assert_eq!(forced_in(&entries, key64(sites::THROTTLE_KEY)), Some(0));
    assert_eq!(
        forced_in(&entries, key64(sites::STEERING_KEY)),
        Some(3 * size)
    );
    assert_eq!(forced_in(&entries, key64(sites::BRAKE_KEY)), None);
    // A cut entry is not read.
    assert_eq!(
        forced_in(&entries[..size - 1], key64(sites::THROTTLE_KEY)),
        None
    );
}
