// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What ROME VI knows about the game: the one executable build it supports, where its functions
//! are, its script natives and how its memory is laid out. Every address here is an offset from the
//! game's image base and only holds for [`image::SUPPORTED_BLAKE3`]; `docs/GAME.md` explains them.
//!
//! Nothing here keeps multiplayer state. The client decides what to do; this crate does it in the
//! game.

pub mod aim_assist;
pub mod blip;
pub mod callhook;
pub mod camera;
pub mod clock;
pub mod crashes;
pub mod doors;
pub mod effects;
pub mod entities;
pub mod every_style;
pub mod fuel;
pub mod gas_probe;
pub mod gfx;
pub mod guards;
pub mod hit_marker;
pub mod hooks;
pub mod hud;
pub mod image;
pub mod map;
pub mod map_props;
pub mod money;
pub mod natives;
pub mod outfit;
pub mod phone;
pub mod phone_model;
pub mod pose;
pub mod probe;
pub mod prompts;
pub mod reduced_damage;
pub mod render_targets;
pub mod repair_service;
pub mod respawn;
pub mod roll;
pub mod saves;
pub mod screens;
pub mod script;
pub mod shot_cameras;
pub mod stream;
pub mod texture_store;
pub mod ui;
pub mod unlocks;
pub mod vehicle_input;
pub mod viewport;
pub mod wasted_screen;

pub use entities::{map_objects, ped_records, player, pools, script_pools, spawn, world_loot};
pub use image::{guard, lock, memory, repair};
pub use script::{frame, holds, shop_type, story};
