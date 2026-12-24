// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay: the player's own overlay over the game (friends, messages, servers,
//! settings), in a host of its own.
//!
//! The same program as the pages' host, started with `--social` by the ROME VI launcher and not
//! by the game (`crate::launch::social`). It runs in an AppContainer, a job and a storage of its
//! own, and shows one page, the launcher's ([`web`]). What it shows travels between it and the
//! launcher, on its two control pipes ([`ipc::ToSocial`], [`ipc::FromSocial`]); nothing of it
//! passes through the game, where servers' scripts run. The game has two links to it, by names
//! the launcher tells it: the picture, which it opens to read alone (`crate::shm`), and a pipe
//! that takes the player's input and nothing else ([`ipc::Input`]).
//!
//! A server has no way in: its pages are in the other host, whose AppContainer may open neither
//! link (`tests/social_isolation.rs`), and no order, function or event of the game's names the
//! overlay.

pub mod events;
pub mod frame;
pub mod ipc;
pub mod repeat;
pub mod state;
pub mod web;

/// What a picture of the social host is of ([`crate::shm::Picture::state`]): the open overlay.
pub const PICTURE_OPEN: u32 = 1;
/// A picture for the closed overlay: toasts, or nothing.
pub const PICTURE_CLOSED: u32 = 2;
/// The open overlay in its compact size ([`frame::place`]).
pub const PICTURE_COMPACT: u32 = 3;

/// How the name of the picture's memory starts; random hex follows.
pub const PICTURE_PREFIX: &str = r"Local\romevi-social-";
/// How the name of the input pipe starts; random hex follows.
pub const INPUT_PREFIX: &str = r"\\.\pipe\romevi-social-";
/// The random part of both names, in hex digits: 128 bits, so neither can be guessed.
pub const NAME_DIGITS: usize = 32;

/// Whether `name` is one of the two links' names: `prefix`, then [`NAME_DIGITS`] of hex.
pub fn is_name(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|random| {
        random.len() == NAME_DIGITS && random.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_links_own_names_are_taken() {
        let random = "0123456789abcdef".repeat(2);
        assert!(is_name(
            &format!("{PICTURE_PREFIX}{random}"),
            PICTURE_PREFIX
        ));
        assert!(is_name(&format!("{INPUT_PREFIX}{random}"), INPUT_PREFIX));
        for other in [
            String::new(),
            random.clone(),
            format!("{PICTURE_PREFIX}{}", &random[1..]),
            format!("{PICTURE_PREFIX}{random}0"),
            format!("{PICTURE_PREFIX}..{}", &random[2..]),
            format!("Global\\romevi-social-{random}"),
        ] {
            assert!(!is_name(&other, PICTURE_PREFIX), "{other}");
        }
    }
}
