// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The carry primitives of `Player` (`player:Carry`, `Drop`, `GetCarrier`, `GetCarried`) and
//! its hooks `Player.OnCarried` and `Player.OnCarryEnded`. The rules are the world's
//! (`crate::world::carries`, `World::carry`): the server checks and keeps every carry, tells
//! every game who carries whom, and ends a carry when it no longer holds.
use super::{hook, player_id};
use crate::world::carries::{CARRY_ENDED, CARRY_STARTED, Refused};
use romevi_script::{Runtime, mlua};
use romevi_session::PlayerId;
use romevi_session::resource::Event;
use std::sync::Weak;

/// The player a script's number names; none for 0.
fn player(id: i64) -> Option<PlayerId> {
    Some(player_id(id)).filter(|id| *id != 0).map(PlayerId::new)
}

/// Add the carry primitives to `primitives`, for resource `name`; nothing without a world (the
/// tests' hosts).
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let (hub, owner) = (world.clone(), name.to_owned());
    primitives.set(
        "carryPlayer",
        lua.create_function(move |_, (carrier, carried): (i64, i64)| {
            let (Some(carrier), Some(carried), Some(shared)) =
                (player(carrier), player(carried), hub.upgrade())
            else {
                return Ok((false, Some("gone")));
            };
            let requires_spawn = shared.requires_spawn();
            let now = std::time::Instant::now();
            let made = shared.decide(|world| {
                let mut decisions = world.carry(carrier, carried, &owner, requires_spawn)?;
                decisions.extend(world.unfasten_for_carry(carrier, carried, now));
                Ok::<_, Refused>(decisions)
            });
            Ok(match made {
                Ok(()) => (true, None),
                Err(refused) => (false, Some(refused.word())),
            })
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "dropCarry",
        lua.create_function(move |_, id: i64| {
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(false);
            };
            Ok(shared
                .decide(|world| world.drop_carry(id).ok_or(()))
                .is_ok())
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "playerCarry",
        lua.create_function(move |_, id: i64| {
            let carry = player(id)
                .zip(hub.upgrade())
                .and_then(|(id, shared)| shared.world(|world| world.carry_of(id)));
            Ok(carry.unzip())
        })?,
    )?;
    Ok(())
}

/// A carry's event from the world, as its hook: `Player.OnCarried(carrier, carried)` or
/// `Player.OnCarryEnded(carrier, carried, reason)`.
pub(super) fn fire(runtime: &mut Runtime, event: &Event) {
    let id = if event.name == CARRY_STARTED {
        "Player.OnCarried"
    } else if event.name == CARRY_ENDED {
        "Player.OnCarryEnded"
    } else {
        return;
    };
    hook(runtime, id, &event.args);
}
