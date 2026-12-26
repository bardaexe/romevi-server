// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of the player for the server (`romevi_session::record`, `player:RecordVoice`,
//! `player:RecordScreen`): of the microphone ([`voice`]) and of the game's picture ([`screen`]).
//!
//! The server orders one (`record`); the game makes it only if the player allowed it before they joined
//! (`crate::pages::permissions`), whatever the server says. A recording runs only while the
//! launcher lists it (`crate::pages::capture::listed`), and ends when the server stops it, the
//! player ends it or takes their yes back in the launcher, the player was away from the game for a
//! while (`crate::pages::capture::sight`), its upload cannot keep up, or the session ends ([`life`]). Its parts go on the capture stream ([`upload`]); the game tells the server on
//! the control stream when it started, would not start or ended ([`requests`]).
//!
//! - the session thread hands it the server's orders ([`receive`]), takes what goes back
//!   and gives the upload its connection's link ([`requests`]);
//! - each frame starts what the launcher lists by now and ends what must end ([`frame`]).

mod life;
mod running;
mod screen;
mod upload;
mod voice;

pub(crate) use running::{clear, faces_are, films, frame, holds, receive, requests};
