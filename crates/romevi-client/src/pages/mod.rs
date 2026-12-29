// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages over the game: the resources' pages (NUI) and the framework's own, their host
//! process ([`host`]), their picture drawn into the game's frames ([`compose`]), pages drawn
//! into the world ([`dui`]), their files and their talk with the server ([`files`]), and the
//! framework's notice ([`notice`]) and its cards the player answers ([`card`]), the player's own overlay ([`social`]) and its place until its
//! page is there ([`opening`]), the pages of a server's apps in the game's phone ([`phone_apps`]), what the player allows the server ([`permissions`]) and the server's
//! radio station ([`radio`]), the field for the server's RCON password ([`console`]), and their numbers when asked for ([`stats`]).

pub(crate) mod capture;
pub(crate) mod card;
pub mod compose;
pub(crate) mod console;
pub(crate) mod dui;
pub(crate) mod files;
pub mod host;
pub(crate) mod notice;
pub(crate) mod opening;
pub(crate) mod permissions;
pub(crate) mod phone_apps;
pub(crate) mod photo;
pub(crate) mod photo_hold;
pub(crate) mod radio;
pub(crate) mod screen_grab;
pub(crate) mod social;
pub(crate) mod stats;
pub(crate) mod voice_badge;
