// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Textures of our own in the game's texture stores: the class of a texture ([`class`]), its
//! console layout ([`tile`], ported), the store file ([`etpf`]) and the alias table that binds
//! names to it ([`edup`]). `docs/design/GAME-TEXTURES.md` explains the formats.

pub mod class;
pub mod edup;
pub mod etpf;
pub mod tile;
