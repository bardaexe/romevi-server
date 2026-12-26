// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `drivetrainRead`, the primitive of the in-game `Drivetrain.Read` (`ingame/drivetrain.lua`):
//! the game is asked for a car's engine speed and gears, for a few vehicles a frame per resource;
//! a vehicle asked again in the same frame is answered from the first time.

use super::*;
use crate::runtime::Resource;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// The most vehicles one resource reads in one frame.
pub(crate) const MOST_VEHICLES_A_FRAME: usize = 8;

/// What `Drivetrain.Read` raises past [`MOST_VEHICLES_A_FRAME`] vehicles in one frame.
fn too_many() -> String {
    format!("Drivetrain.Read: at most {MOST_VEHICLES_A_FRAME} vehicles a frame; call it less often")
}

/// The vehicles read in one frame, with the game's answers.
#[derive(Default)]
struct Frame {
    at: Option<Duration>,
    read: Vec<(String, serde_json::Value)>,
}

impl Frame {
    /// The answer for `vehicle` at `now`: the one given earlier this frame, or `ask`'s, or an
    /// error past the frame's vehicles.
    fn answer(
        &mut self,
        now: Duration,
        vehicle: &str,
        ask: impl FnOnce() -> Result<serde_json::Value, String>,
    ) -> Result<serde_json::Value, String> {
        if self.at != Some(now) {
            self.at = Some(now);
            self.read.clear();
        }
        if let Some((_, known)) = self.read.iter().find(|(seen, _)| seen == vehicle) {
            return Ok(known.clone());
        }
        if self.read.len() >= MOST_VEHICLES_A_FRAME {
            return Err(too_many());
        }
        let answer = ask()?;
        self.read.push((vehicle.to_owned(), answer.clone()));
        Ok(answer)
    }
}

impl Runner {
    /// `drivetrainRead(guid)`: `{ rpm, gear, nextGear, gears }` of the vehicle, or nil where
    /// the game cannot read it. Raises past [`MOST_VEHICLES_A_FRAME`] vehicles a frame.
    pub(super) fn drivetrain(
        &self,
        primitives: &mlua::Table,
        resource: &Resource,
        name: &str,
    ) -> mlua::Result<()> {
        let lua = &resource.vm.lua;
        let (game, owner, clock) = (
            self.game.clone(),
            name.to_owned(),
            Arc::clone(&resource.state),
        );
        let frame: Arc<Mutex<Frame>> = Arc::default();
        primitives.set(
            "drivetrainRead",
            lua.create_function(move |lua, vehicle: String| {
                let now = locked(&clock)?.now;
                let ask = || match &game {
                    None => Ok(serde_json::Value::Null),
                    Some(game) => game
                        .drivetrain(&owner, vec![serde_json::json!(vehicle)])
                        .map(|results| results.into_iter().next().unwrap_or_default())
                        .map_err(|why| format!("Drivetrain.Read: {why}")),
                };
                let answer = locked(&frame)?.answer(now, &vehicle, ask);
                crate::to_lua(lua, &answer.map_err(mlua::Error::runtime)?)
            })?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn a_vehicle_is_asked_once_a_frame_and_eight_at_most() {
        let mut frame = Frame::default();
        let asked = std::cell::Cell::new(0);
        let read = |frame: &mut Frame, now, vehicle: &str| {
            frame.answer(now, vehicle, || {
                asked.set(asked.get() + 1);
                Ok(serde_json::json!(vehicle))
            })
        };
        for index in 0..MOST_VEHICLES_A_FRAME {
            assert!(read(&mut frame, FRAME, &index.to_string()).is_ok());
        }
        assert_eq!(read(&mut frame, FRAME, "0"), Ok(serde_json::json!("0")));
        assert_eq!(read(&mut frame, FRAME, "ninth"), Err(too_many()));
        assert_eq!(
            read(&mut frame, FRAME * 2, "ninth"),
            Ok(serde_json::json!("ninth"))
        );
        assert_eq!(asked.get(), MOST_VEHICLES_A_FRAME + 1);
    }
}
