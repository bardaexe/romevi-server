// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mapPropsNear`, the primitive of the in-game `MapProp.FindNear` (`ingame/mapprop.lua`): the
//! game is asked for the map's own props near a place, at most once a frame per resource.

use super::*;
use crate::runtime::Resource;
use mlua::Value;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// What `MapProp.FindNear` raises when it is asked twice in one frame.
const ONCE_A_FRAME: &str = "MapProp.FindNear: once a frame at most; call it less often";

impl Runner {
    /// `mapPropsNear(x, y, z, radius, models)`: the game's answer as a list of
    /// `{ model, position = {x, y, z}, rotation = {pitch, roll, heading}?, distance }`, nearest
    /// first; an empty list where the game cannot look. Raises past once a frame.
    pub(super) fn map_props(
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
        let asked: Arc<Mutex<Option<Duration>>> = Arc::new(Mutex::new(None));
        primitives.set(
            "mapPropsNear",
            lua.create_function(
                move |lua, (x, y, z, radius, models): (f64, f64, f64, f64, Vec<i64>)| {
                    let now = locked(&clock)?.now;
                    let mut last = locked(&asked)?;
                    if *last == Some(now) {
                        return Err(mlua::Error::runtime(ONCE_A_FRAME));
                    }
                    *last = Some(now);
                    drop(last);
                    let Some(game) = &game else {
                        return lua.create_table().map(Value::Table);
                    };
                    let args = vec![
                        serde_json::json!(x),
                        serde_json::json!(y),
                        serde_json::json!(z),
                        serde_json::json!(radius),
                        serde_json::json!(models),
                    ];
                    match game.map_props(&owner, args) {
                        Ok(props) => crate::to_lua(lua, &serde_json::Value::Array(props)),
                        Err(why) => Err(mlua::Error::runtime(format!("MapProp.FindNear: {why}"))),
                    }
                },
            )?,
        )
    }
}
