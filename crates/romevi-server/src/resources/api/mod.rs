// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of the script API's classes: one file per class or group, named as the
//! class's files in `romevi-script/src/api/` (`player.lua`, `player.api.toml`...). Each adds the
//! primitives its class file builds on.

pub(super) mod anticheat;
pub(super) mod arrival;
pub(super) mod assets;
pub(super) mod blip;
pub(super) mod bucket;
pub(super) mod characterswitcher;
pub(super) mod database;
pub(super) mod dialog;
pub(super) mod door;
pub(super) mod entity;
mod fight;
pub(crate) mod files;
pub(super) mod interaction;
#[cfg(test)]
mod map;
pub(super) mod marker;
pub(super) mod menu;
pub(super) mod notice;
pub(super) mod object;
mod occluder;
pub(super) mod particleeffect;
pub(super) mod pauseentry;
pub(super) mod pausemenu;
pub(super) mod pausepage;
pub(super) mod ped;
pub(super) mod personalvehicle;
pub(super) mod phone;
pub(super) mod pickup;
pub(super) mod player;
pub(super) mod recording;
pub(super) mod relationshipgroup;
pub(super) mod server;
pub(super) mod storage;
pub(super) mod streets;
pub(super) mod textures;
pub(super) mod vehicle;
pub(super) mod voice;
pub(super) mod voiceplayback;
pub(super) mod wardrobe;
pub(super) mod world;
pub(super) mod worldevent;
