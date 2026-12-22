// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects that resources create (phase 4 of `docs/design/SERVER-AUTHORITY.md`): props, doors
//! and pickups, the server's side. They are registry entities (`crate::world::entities`) of kind
//! object, whose detail ([`ObjectDetail`]) says what they are for.
//!
//! - **Props.** Physical, simulated by a nearby game like a vehicle nobody drives, or frozen
//!   (`FreezeEntityPosition`), and then nobody simulates them: the server's place is all there
//!   is.
//! - **Doors**: a resource adds a door of the map to the door system
//!   (`Door.Add(name, model, position)`): a hash of `door:<resource>:<name>` names it from then
//!   on, and the door is the map's door of that model near that point. The server holds
//!   whether it is locked; every game near it applies that. Opening an unlocked door is each
//!   game's own.
//! - **Pickups.** A game whose player reaches one says so (`pickup.take`). The server checks the
//!   player is in the world, alive, within [`PICKUP_REACH`] and that the pickup is there, puts it
//!   to the resources (`romevi:pickingUp` `{pickup, model}`, which a handler refuses with
//!   `CancelEvent()`), checks again, and the first taker has it: the game is answered
//!   with the order `pickup` `{entity, granted, code}`, resources hear `romevi:pickupCollected`
//!   `{pickup, model}` with the taker as `source`, and the pickup is hidden for everyone. It comes
//!   back after the resource's respawn time (`romevi:pickupRespawned` `{pickup}`), or, without
//!   one, leaves the world. What a pickup gives is the resource's to decide.
//!
//! Map props (lamp posts, fences) are not shared as entities; the map's objects that a player
//! breaks or loots (a display case, a till) are held by their model and place (`map`).
//!
//! Here: the pickups' events and limits (`pickups`), the map's broken and looted objects
//! (`map`); the `World` methods are `world::rules::objects` and `world::rules::map_objects`.
pub(crate) mod map;
mod pickups;

pub(crate) use pickups::{
    COLLECTED, MAX_RESPAWN, PICKING_UP, PICKUP_REACH, RESPAWNED, answer, respawned,
};
