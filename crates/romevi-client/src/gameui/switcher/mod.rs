// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character switcher (`CharacterSwitcher`): the characters the server's resources offer this
//! player, on the key the story uses for its own switch.
//!
//! They are shown on the game's own switch, the two tiles its HUD fades in in the bottom right corner
//! (`romevi_game::ui::switch_tiles`): its look, its place and its movement are the game's. The tiles are
//! two and no more, so more characters take turns on them. On a server the key never reaches the story
//! (`world::systems::controls`, which reads the key first, [`key_held`]) and the story's script does not
//! touch the tiles. The page has no names: the highlighted character's words are drawn beside the
//! tiles. Where the game's tiles cannot be used, the same two are drawn by us.
//!
//! [`state`] is the packets and the frame, [`wheel`] is what the buttons do, [`tiles`] who is on the
//! game's tiles, [`layout`] where our own things are, [`portraits`] who is seen, [`art`] the few textures
//! of our own.
//!
//! A camera for the switch (the story's goes up to the sky and down again) has its place where a
//! choice is told, in [`Switcher`]'s `step`: the server's resource answers the choice, and is the one
//! that would ask for it.

mod art;
mod layout;
mod portraits;
mod state;
mod tiles;
mod wheel;

pub(crate) use state::key_held;
pub(super) use state::{Switcher, ours};
