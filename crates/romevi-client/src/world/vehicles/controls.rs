// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A driver's controls: read where a car is driven, written to its copies so their wheels steer
//! and spin as the driver's do, standing still too.
//!
//! Both go through the car's control component (`romevi_game::vehicle_input`), only for cars,
//! quads and motorbikes, and only when this build's functions are where they are expected; when
//! they are not, nothing is read or written. The natives that steer a car or pull its handbrake
//! are not used instead: in this build they can fault on a car whose controls are not set up.

use romevi_game::vehicle_input::{self, Controls};
use romevi_session::inputs::Inputs;
use serde_json::Value;

use crate::game::Game;

use super::copies::guid;

/// How a copy's controls were last written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Written {
    /// Not since it was last let go: its own AI and physics have it.
    #[default]
    Never,
    /// Through its control component.
    Component,
    /// Not: the control component is not reachable for it.
    Unreachable,
}

impl Written {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Never => "let go",
            Self::Component => "written to its control component",
            Self::Unreachable => "not written (its control component is not reachable)",
        }
    }
}

/// The controls of the car `vehicle` as its driver has them; all 0 when they cannot be read.
pub(super) fn read(game: &Game, vehicle: &Value) -> Inputs {
    let Some(value) = guid(vehicle) else {
        return Inputs::default();
    };
    // SAFETY: on the game's main thread, from the frame tick, as `Game` is.
    let read = unsafe { vehicle_input::read(game.image(), value) };
    read.map_or_else(Inputs::default, |controls| Inputs {
        steering: controls.steering,
        throttle: controls.throttle,
        brake: controls.brake,
        handbrake: controls.handbrake,
    })
}

/// Write the driver's controls `wanted` to the copy `vehicle`, which `written` says how they were
/// last written; how they are now. A copy whose controls are all 0 is let go, once with neutral
/// controls.
pub(super) fn write(game: &Game, vehicle: &Value, wanted: &Inputs, written: Written) -> Written {
    let idle = *wanted == Inputs::default();
    if idle && written == Written::Never {
        return Written::Never;
    }
    let controls = Controls {
        steering: wanted.steering,
        throttle: wanted.throttle,
        brake: wanted.brake,
        handbrake: wanted.handbrake,
    };
    // SAFETY: on the game's main thread, from the frame tick, as `Game` is.
    let component = guid(vehicle)
        .is_some_and(|value| unsafe { vehicle_input::write(game.image(), value, controls) });
    match (idle, component) {
        (true, _) => Written::Never,
        (false, true) => Written::Component,
        (false, false) => Written::Unreachable,
    }
}
