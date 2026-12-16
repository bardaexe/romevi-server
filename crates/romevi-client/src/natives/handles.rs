// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own handles for what the server names: a shared entity's copy, a player's ped.

use romevi_game::image::Image;
use romevi_session::natives;
use serde_json::Value;

use super::execute::run;
use crate::world::registry;

/// This game's entity for a shared one (a vehicle, ped or object), if it has its copy.
pub(crate) fn shared_local(id: romevi_session::entity::EntityId) -> Option<u128> {
    registry::vehicle(id)
        .or_else(|| registry::ped(id))
        .or_else(|| registry::object(id))
}

/// This player's id on the server, while online.
fn me() -> Option<romevi_session::PlayerId> {
    match crate::platform::session::session()?.status() {
        crate::platform::session::Status::Online { player } => {
            Some(romevi_session::PlayerId::new(player))
        }
        _ => None,
    }
}

/// The ped this game shows for a player: the local player's own, or another's stand-in.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn player_ped(image: &Image, player: u64) -> Option<u128> {
    let id = romevi_session::PlayerId::new(player);
    if Some(id) == me() {
        // SAFETY: the caller's promise.
        let ped = unsafe { run(image, "PLAYER_PED_ID", &[]) }.ok()?;
        let guid = ped.first()?.as_str()?;
        return u128::from_str_radix(guid, 16)
            .ok()
            .filter(|guid| *guid != 0);
    }
    registry::stand_in(id)
}

/// The API objects among an in-game function's arguments become this game's handles for them,
/// or nothing when it does not have them (`romevi_session::natives::resolve_arguments`).
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn arrive(image: &Image, args: &mut [Value]) {
    // SAFETY: the caller's promise.
    natives::resolve_arguments(args, &shared_local, &|player| unsafe {
        player_ped(image, player)
    });
}
