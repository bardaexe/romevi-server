// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A car's engine speed and gears for an in-game function (`Drivetrain.Read`, through the
//! runtime's bridge), read from its gearbox component (`romevi_game::vehicle_input::drivetrain`).
//!
//! On a build whose functions are not the expected ones nothing is read, and the log says so
//! once. The vehicle is checked again here: the bridge is a boundary.

use std::sync::atomic::{AtomicBool, Ordering};

use romevi_game::image::Image;
use romevi_game::vehicle_input::drivetrain::{self, Drivetrain};
use serde_json::{Value, json};

/// Whether the log already said that this build's gearbox lookup is not the expected one.
static TOLD_UNSUPPORTED: AtomicBool = AtomicBool::new(false);

/// `[guid]`: the vehicle's script value, checked.
fn vehicle(args: &[Value]) -> Result<u128, String> {
    args.first()
        .and_then(Value::as_str)
        .and_then(|guid| u128::from_str_radix(guid, 16).ok())
        .filter(|guid| *guid != 0)
        .ok_or_else(|| "the vehicle must be a handle".to_owned())
}

fn told(read: Option<Drivetrain>) -> Value {
    read.map_or(Value::Null, |read| {
        json!({
            "rpm": read.rpm,
            "gear": read.gear,
            "nextGear": read.next_gear,
            "gears": read.gears,
        })
    })
}

/// The bridge's answer to a read: one object, or null when the vehicle cannot be read.
pub(crate) fn read(image: &Image, args: &[Value]) -> Result<Vec<Value>, String> {
    let vehicle = vehicle(args)?;
    if !drivetrain::available(image) {
        if !TOLD_UNSUPPORTED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "drivetrain: this game build's gearbox lookup is not the expected one; \
                 Drivetrain.Read reads nothing"
            );
        }
        return Ok(vec![Value::Null]);
    }
    // SAFETY: the bridge answers only inside the frame's in-game functions, on the game's main
    // thread inside the framework's script scope (`ingame::scripts`).
    Ok(vec![told(unsafe { drivetrain::read(image, vehicle) })])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vehicle_is_checked_again_at_the_bridge() {
        assert_eq!(
            vehicle(&[json!("00000000000000000000000000000100")]),
            Ok(0x100)
        );
        for args in [
            vec![],
            vec![json!(7)],
            vec![json!("0")],
            vec![json!("not hex")],
        ] {
            assert!(vehicle(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_reading_is_told_with_the_script_s_names() {
        let read = Drivetrain {
            rpm: 0.5,
            gear: 0,
            next_gear: 1,
            gears: 6,
        };
        assert_eq!(
            told(Some(read)),
            json!({"rpm": 0.5, "gear": 0, "nextGear": 1, "gears": 6})
        );
        assert_eq!(told(None), Value::Null);
    }
}
