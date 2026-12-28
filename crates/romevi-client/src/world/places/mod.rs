// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game, as the server's owner set it (the order `features`,
//! [`romevi_session::features`]): the map, the places, the game's activities and street events.
//!
//! - **The map.** `map_revealed` opens the whole map once free roam has begun:
//!   - the fog of war (the pause map's and the radar's, fog [`fog::FOG_ID`], the one the game's
//!     scripts use) is revealed by a pass over a grid of the world ([`grid`]): each point that
//!     is still fogged is revealed (`SET_MINIMAP_FOW_REVEAL_COORDINATE`), a region at a time, a
//!     slice of points a frame. The pass runs once a session, and again when the setting turns
//!     on; nothing in free roam fogs the map again. Turned off, the fog of war is reset
//!     (`RESET_MINIMAP_FOW`): the map is fogged again, the places already visited included;
//!   - the radar's own flag (`SET_MINIMAP_HIDE_FOW`) is set beside it, again every few seconds
//!     since the game's scripts set it too, and given back once when the setting turns off.
//!
//!   Marking every location discovered waits for the location registry's natives to be proven.
//! - **The idle entry.** On every server the game's "Explore Leonida" entry is never built
//!   ([`romevi_game::map`]): one byte of the story's map library, changed once the library is
//!   loaded, only when its bytes are exactly the game's. Checked every second, so a library the
//!   game loads again is changed again.
//! - **The story's holds.** The game's story holds whole categories of places (cash machines,
//!   shops, property, ...) until its missions release them, which never happens in free roam
//!   ([`romevi_game::holds`]). Every few seconds the holds are read and logged when they change,
//!   and each is released in the holding script's own scope (a release only removes the caller's
//!   hold), unless its category's switches are all off ([`categories::decide`]). This runs from
//!   the frame driver, outside the framework's own scope ([`holds`]).
//! - **The framework's own holds.** A category whose switches are all off (cash machines, shops,
//!   property, the activities' locations and basketball courts, collectibles, stunt jumps, photo
//!   ops, personal vehicles: [`categories::GOVERNED`]) is held by the framework's own thread too, once, inside its
//!   own scope, and released once when a switch turns on again ([`own`]). The story's release
//!   leaves the framework's holds alone; one no longer listed is made again. All of this reads a
//!   listed category as held off the map; whether the game means that, or the category switched
//!   on, is one constant ([`categories::LISTED_MEANS`]), to be settled in the game.
//! - **The places, activities and street events** are logged as they arrive; each place type
//!   takes effect when it is released.
//!
//! Until the server's features arrive, nothing here changes the game.

mod categories;
mod fog;
mod grid;
mod holds;
mod leave;
mod own;
mod tick;

#[cfg(test)]
mod tests;

pub(crate) use holds::holds;
pub(crate) use leave::{held, leave};
pub(crate) use tick::{clear, received, tick};
