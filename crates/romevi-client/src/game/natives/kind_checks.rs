// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The kind of the entity a resource gives a native first, as the game has it, for the natives
//! held to one kind (`romevi_natives::check_entity_kind`): looked up with the game's own lookup
//! and its kind byte read (`romevi_game::pools`), as the seat check does.

use romevi_natives::EntityKind;

/// What the game finds for the 16 bytes of an entity argument; none for no entity, or for one
/// that is no person, vehicle or object.
///
/// # Safety
/// Inside the framework's script scope, on the game's main thread, in the frame tick (the
/// lookup takes the game's entity lock).
pub(super) unsafe fn kind(image: &romevi_game::image::Image, value: u128) -> Option<EntityKind> {
    use romevi_game::hooks::decode::Memory;
    use romevi_game::pools::{OBJECT, PED, VEHICLE, field};
    // SAFETY: the caller's promise.
    let address = unsafe { romevi_game::hooks::entity_address(image, value) }?;
    match image.u8(address + field::KIND)? {
        PED => Some(EntityKind::Ped),
        VEHICLE => Some(EntityKind::Vehicle),
        OBJECT => Some(EntityKind::Object),
        _ => None,
    }
}
