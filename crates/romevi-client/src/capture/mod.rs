// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of the player for the server (`romevi_session::record`, `player:RecordVoice`,
//! `player:RecordScreen`): of the microphone ([`voice`]) and of the game's picture ([`screen`]).
//!
//! The server orders one (`record`); the game asks the player's consent first
//! (`crate::pages::capture`: kept by the launcher, or asked on the framework's prompt) and
//! refuses what they did not allow, whatever the server says. A recording runs only while the
//! captures' sign over the game shows it (`crate::pages::capture::sign`), and ends when the
//! server stops it, the player holds the stop key, the player takes their yes back in the
//! launcher, the sign could not be shown for a while, its upload cannot keep up, or the session
//! ends ([`life`]). Its parts go on the capture stream ([`upload`]); the game tells the server on
//! the control stream when it started, would not start or ended ([`requests`]).
//!
//! - the session thread hands it the server's orders ([`receive`]), takes what goes back
//!   and gives the upload its connection's link ([`requests`]);
//! - each input poll says which keys are held ([`keys`]);
//! - each frame moves the sign and ends what must end ([`frame`]).

mod life;
mod running;
mod screen;
mod upload;
mod voice;

pub(crate) use running::{clear, frame, keys, receive, requests};
