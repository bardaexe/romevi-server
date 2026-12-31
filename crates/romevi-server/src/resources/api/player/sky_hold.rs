// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The sky-hold primitives of `Player` (`player:SetSkyHold`, `GetSkyHold`): this resource's
//! hold of one player's time of day and weather (`crate::world::routing` keeps it,
//! `crate::app::Hub::set_sky_hold` sends it). Only with the server's world. The class checks
//! the arguments; these trust them.
//!
//! - `P.setSkyHold(id, hour, minute, weather?)`: `true`; `false, 'gone'`; or `false` and the
//!   error of a player held by too many resources.
//! - `P.clearSkyHold(id)`: `true`, or `false, 'gone'`.
//! - `P.skyHold(id)`: this resource's hour, minute and weather (nil: the bucket's), or nothing.
use std::sync::Weak;

use romevi_script::mlua;
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::resources::api::bucket::{SECONDS_PER_HOUR, SECONDS_PER_MINUTE};
use crate::world::routing::{Held, HoldRefused};

/// What a script is given: whether it was done, and why not.
type Answer = (bool, Option<&'static str>);

/// The player of a script's id; none for 0 or a negative number.
fn player(value: i64) -> Option<PlayerId> {
    u64::try_from(value)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// `resource`'s hold of player `id`'s sky set to `held` (none lets go).
fn set(hub: &Weak<Hub>, resource: &str, id: i64, held: Option<Held>) -> Answer {
    let (Some(id), Some(shared)) = (player(id), hub.upgrade()) else {
        return (false, Some(HoldRefused::Gone.word()));
    };
    match shared.set_sky_hold(id, resource, held) {
        Ok(()) => (true, None),
        Err(refused) => (false, Some(refused.word())),
    }
}

pub(super) fn primitives(
    resource: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let (hub, name) = (world.clone(), resource.to_owned());
    primitives.set(
        "setSkyHold",
        lua.create_function(
            move |_, (id, hour, minute, weather): (i64, u32, u32, Option<u32>)| {
                let seconds = hour * SECONDS_PER_HOUR + minute * SECONDS_PER_MINUTE;
                Ok(set(&hub, &name, id, Some(Held { seconds, weather })))
            },
        )?,
    )?;
    let (hub, name) = (world.clone(), resource.to_owned());
    primitives.set(
        "clearSkyHold",
        lua.create_function(move |_, id: i64| Ok(set(&hub, &name, id, None)))?,
    )?;
    let (hub, name) = (world.clone(), resource.to_owned());
    primitives.set(
        "skyHold",
        lua.create_function(move |_, id: i64| {
            let held = player(id)
                .zip(hub.upgrade())
                .and_then(|(id, shared)| shared.sky_hold(id, &name));
            Ok(match held {
                Some(held) => (
                    Some(held.seconds / SECONDS_PER_HOUR),
                    Some(held.seconds % SECONDS_PER_HOUR / SECONDS_PER_MINUTE),
                    held.weather,
                ),
                None => (None, None, None),
            })
        })?,
    )?;
    Ok(())
}
