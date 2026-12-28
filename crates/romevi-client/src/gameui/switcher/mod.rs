// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character switcher (`CharacterSwitcher`): the characters the server's resources offer this
//! player, on the key the story uses for its own switch.
//!
//! The story's own switcher cannot take them: its screen is filled by the story's scripts with two
//! fixed people, whose names, order and pictures are part of it. So on a server its key never
//! reaches it (`world::systems::controls`, which reads the key first, [`key_held`]), and this one is drawn with
//! the game's own fonts and portraits instead.
//!
//! [`state`] is the packets and the frame, [`wheel`] is what the buttons do, [`layout`] where things are,
//! [`portraits`] who is seen, [`art`] the few textures of our own.
//!
//! A camera for the switch (the story's goes up to the sky and down again) has its place where a
//! choice is told, in [`Switcher`]'s `step`: the server's resource answers the choice, and is the one
//! that would ask for it.

mod art;
mod layout;
mod portraits;
mod state;
mod wheel;

pub(crate) use state::key_held;
pub(super) use state::{Switcher, ours};
