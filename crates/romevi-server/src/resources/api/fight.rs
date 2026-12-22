// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Fight.SetWeaponLoudness` and `Fight.GetWeaponLoudness`
//! (`romevi-script/src/api/fight.lua`): how far a weapon's shots are heard, and so shown
//! through cover (`crate::world::sight::loud`). Taken at once, under the world's lock, so a
//! resource reads back what it set; it goes back to the default when the resource stops, as its
//! other fight rules do.
use std::sync::Weak;

use romevi_script::FightRule;
use romevi_script::mlua::{self, Lua};

use crate::app::Hub;
use crate::world::sight::loud::SHOT_RANGE;

use super::entity::set;

/// Add the loudness primitives to `primitives`, for resource `name`.
pub(super) fn primitives(name: &str, lua: &Lua, world: Option<&Weak<Hub>>) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let primitives = romevi_script::primitives(lua)?;
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        &primitives,
        "setWeaponLoudness",
        lua.create_function(move |_, (weapon, metres): (u32, Option<f32>)| {
            let Some(hub) = hub.upgrade() else {
                return Ok(false);
            };
            let rule = FightRule::WeaponLoudness { weapon, metres };
            hub.world(|world| world.fight_rules.change(&resource, rule));
            Ok(true)
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        &primitives,
        "weaponLoudness",
        lua.create_function(move |_, weapon: u32| {
            let range = hub.upgrade().map_or(SHOT_RANGE, |hub| {
                hub.world(|world| world.fight_rules.loudness(weapon))
                    .unwrap_or(SHOT_RANGE)
            });
            Ok(range)
        })?,
    )
}
