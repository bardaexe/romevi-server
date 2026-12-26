// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game the in-game functions' tests run in.
use super::gfx_tests;
use crate::Game;
use serde_json::json;
use std::sync::Mutex;

/// A game whose natives answer from a list (`PLAYER_PED_ID` is entity 7, `GET_ENTITY_HEALTH` 150,
/// every model is valid and loaded) and which notes what was called.
#[derive(Default)]
pub(super) struct FakeGame {
    pub(super) calls: Mutex<Vec<(String, Vec<serde_json::Value>)>>,
    /// The game movie calls, as `romevi_session::gfx::calls` numbers them.
    pub(super) movies: Mutex<Vec<(u64, Vec<serde_json::Value>)>>,
}

impl Game for FakeGame {
    fn invoke(
        &self,
        _: &str,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let table = romevi_natives::table();
        let name = table.by_hash(hash).map(|n| n.name).unwrap_or_default();
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((name.to_owned(), args.clone()));
        }
        Ok(match name {
            "PLAYER_PED_ID" => vec![json!(format!("{:032X}", 7))],
            "GET_ENTITY_HEALTH" => vec![json!(150)],
            "IS_MODEL_VALID" | "HAS_MODEL_LOADED" => vec![json!(true)],
            "_GET_PED_EQUIPPED_WEAPON_GUID" => vec![json!(GUID)],
            "_GET_RANDOM_POINT_NEAR_COORDS" => vec![json!(true), json!({ "struct": POINT })],
            // A vehicle of its own for each value of the flags.
            "GET_CLOSEST_VEHICLE" => vec![json!(format!(
                "{:032X}",
                VEHICLES
                    + args
                        .last()
                        .and_then(|flags| flags.as_u64())
                        .unwrap_or_default()
            ))],
            _ => vec![],
        })
    }

    /// Notes the call as `screen_text <call>`; sets keep, a width is a quarter of the screen.
    fn screen_text(
        &self,
        _: &str,
        call: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((format!("screen_text {call}"), args));
        }
        Ok(vec![if call == 4 { json!(0.25) } else { json!(true) }])
    }

    fn gfx(
        &self,
        _: &str,
        which: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let mut movies = self.movies.lock().map_err(|e| e.to_string())?;
        gfx_tests::answer(&mut movies, which, args)
    }

    fn map_props(
        &self,
        _: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(("mapProps".to_owned(), args));
        }
        Ok(vec![
            json!({"model": 7, "position": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 90.0], "distance": 1.5}),
            json!({"model": -2, "position": [4.0, 5.0, 6.0], "distance": 2.5}),
        ])
    }

    /// Notes the read as `drivetrain`; a vehicle `GET_CLOSEST_VEHICLE` gave is in second gear,
    /// anything else is not read.
    fn drivetrain(
        &self,
        _: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(("drivetrain".to_owned(), args.clone()));
        }
        let vehicle = args
            .first()
            .and_then(|guid| guid.as_str())
            .unwrap_or_default();
        let ours = u128::from_str_radix(vehicle, 16).is_ok_and(|guid| guid >= u128::from(VEHICLES));
        Ok(vec![if ours {
            json!({"rpm": 0.5, "gear": 2, "nextGear": 3, "gears": 6})
        } else {
            serde_json::Value::Null
        }])
    }
}

/// The first vehicle `GET_CLOSEST_VEHICLE` gives.
const VEHICLES: u64 = 0x100;
/// The weapon GUID `_GET_PED_EQUIPPED_WEAPON_GUID` writes.
pub(super) const GUID: &str = "000000000000000A000000000000000B";
/// The struct `_GET_RANDOM_POINT_NEAR_COORDS` leaves: the point (4, 5, 6) at offset 8.
const POINT: &str = "0000000000000000000080400000A0400000C0400000000000000000";
