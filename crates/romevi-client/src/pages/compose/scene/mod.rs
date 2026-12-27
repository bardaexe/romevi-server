// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages in the world drawn into the game's own picture of the world: after the world is drawn,
//! brought to the size of the screen, exposed and coloured, and before the game lays its HUD and
//! menus over it. So nothing of the HUD is ever under a page, and a page has its own colours by day
//! and by night, as a screen that glows has: before the game exposes its picture, a page's white
//! would have to follow what the game's eye is used to.
//!
//! - **Where.** The world's picture is found by what the game does with it ([`choose`]). The list
//!   that colours it says with a barrier that it is done, and only later lists read it to lay the
//!   HUD over it: a list of ours is submitted right after that one ([`lists`]). It takes the
//!   picture as the game's left it and leaves it so, and nothing of the game's lists changes.
//! - **What with.** The camera and the depth of the same frame ([`super::depth`]).
//! - **When not.** The world is drawn and no such place is found for a while ([`PATIENCE`]):
//!   the pages are drawn over the finished picture instead, HUD and all, and the log says so once.

mod choose;
mod follow;
mod lists;
mod pages;
mod steps;
#[cfg(test)]
mod tests;

pub(super) use follow::{Where, begin, done_after, place, presented, seen, waits};
pub(super) use pages::{record, rest, shown_as, submitted};
pub(super) use steps::concerns;
