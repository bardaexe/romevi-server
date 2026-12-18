// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages over the game: the resources' pages (NUI) and the framework's own, their host
//! process ([`host`]), their picture drawn into the game's frames ([`compose`]), pages drawn
//! into the world ([`dui`]), their files and
//! their talk with the server ([`files`]), and the framework's notice ([`notice`]) and profile
//! prompt ([`profile_prompt`]).

pub mod compose;
pub(crate) mod dui;
pub(crate) mod files;
pub mod host;
pub(crate) mod notice;
pub(crate) mod profile_prompt;
