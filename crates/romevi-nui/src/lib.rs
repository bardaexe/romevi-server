// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! NUI: the pages (`ui_page`) of a server's resources, shown over the game.
//!
//! The game does not run a browser. `romevi-nui.exe`, a process of its own beside the game,
//! does: it loads every resource's page in one off-screen view (each in a frame of its own,
//! drawn over the whole screen), and hands the picture to the game through shared memory ([`shm`]). The game
//! (`romevi-client.dll`) tells it what to load and what the server said, and gives it the
//! mouse and keyboard while a page has the focus ([`ipc`]). There is no web server: the
//! engine asks about every request before it makes it ([`web`]), a page's files come from the
//! player's cache through the game, its callbacks (`fetch('https://<resource>/<name>')`) go
//! to the game, and every other address is refused but for the sites its manifest lists.
//! The game starts the program locked down ([`launch`]), and with the servers' pages it connects only
//! to addresses on the internet, never to this PC or its network, on Windows and under Wine alike
//! ([`guard`]).
//!
//! The same program with `--social` shows the player's own overlay to the game:
//! another process, held apart from the pages' ([`social`]).
//!
//! The engine is Servo, behind the `engine` feature; nothing else here depends on it. Its sound
//! and video (feature `media`) play in the host's process, at the level the game sets ([`audio`]);
//! H.264 video is decoded by Windows' own decoder (`h264`), Motion JPEG video by our own
//! ([`jpeg`]), and Ogg goes through a fix for GStreamer's Ogg demuxer ([`ogg`]).
pub mod console;
pub mod guard;
pub mod keys;
#[cfg(windows)]
pub mod launch;
mod media;
mod shared;
pub mod social;
pub mod web;

pub use media::jpeg;
pub use media::ogg;
#[cfg(all(windows, feature = "media"))]
pub use media::{h264, sound_tap};
#[cfg(windows)]
pub use shared::shm;
pub use shared::{audio, ipc, pace, sound};
