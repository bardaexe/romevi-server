// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages over the game: the resources' pages (NUI) and the framework's own, their host
//! process ([`host`]), their picture drawn into the game's frames ([`compose`]), pages drawn
//! into the world ([`dui`]), their files and their talk with the server ([`files`]), and the
//! framework's notice ([`notice`]), profile prompt ([`profile_prompt`]) and the server's radio
//! station ([`radio`]), the player's consent to captures and their sign ([`capture`]), and
//! their numbers when asked for ([`stats`]).

pub(crate) mod capture;
pub mod compose;
pub(crate) mod dui;
pub(crate) mod files;
pub mod host;
pub(crate) mod notice;
pub(crate) mod photo;
pub(crate) mod profile_prompt;
pub(crate) mod radio;
pub(crate) mod screen_grab;
pub(crate) mod site_consent;
pub(crate) mod stats;
pub(crate) mod voice_badge;
