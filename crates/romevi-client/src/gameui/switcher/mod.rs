// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character switcher (`CharacterSwitcher`): the characters the server's resources offer this
//! player, on the key the story uses for its own switch.
//!
//! Up to two are shown on the game's own switch, the two tiles its HUD fades in in the bottom right corner
//! (`romevi_game::ui::switch_tiles`): its look, its place and its movement are the game's. It has two tiles
//! and no more, so a longer row is drawn by us in the same measures, colours and corner. A script says how
//! many tiles there are at once; without its word it is every character there is room for, and the row
//! moves with the highlight beyond that. On a server the key never reaches the story
//! (`world::systems::controls`, which reads the key first, [`key_held`]) and the story's script does not
//! touch the tiles. The page has no names: the name, the line and the count are drawn beside the
//! tiles, each only when a script asks for it. Where the game's tiles cannot be used, all are drawn by us.
//!
//! [`state`] is the packets and the frame, [`wheel`] is what the buttons do, [`tiles`] who is on the
//! game's tiles, [`layout`] where our own things are, [`portraits`] who is seen, [`art`] the few textures
//! of our own, [`help`] the help box that names its buttons.
//!
//! A camera for the switch (the story's goes up to the sky and down again) has its place where a
//! choice is told, in [`Switcher`]'s `step`: the server's resource answers the choice, and is the one
//! that would ask for it.

mod album;
mod art;
mod help;
mod layout;
mod portraits;
mod state;
mod tiles;
mod wheel;

pub(crate) use state::key_held;
pub(super) use state::{Switcher, ours};
