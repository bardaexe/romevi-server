// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! Every style on every body: what it takes for a street person's style (a hairstyle, a tattoo,
//! a piercing, make-up, nails, a grill) to go on a person of the character screen's bodies.
//!
//! Ported from ExtendedShops, which does the same for the story characters:
//!
//! - **Bringing a style in** ([`outfits`], [`kits::model_of_kit`]): many styles are in the game's
//!   kit store only while an outfit of a street person who wears them is loaded; a piece whose kit
//!   is not there is refused. The game's character kit files say which model brings which kit, and
//!   asking the game to load that model's first outfit brings it in (ExtendedShops
//!   `src/styles/npc_outfits.cpp`, `src/generated/npc_kit_models.hpp`).
//! - **Fitting it to the body** ([`fit`], [`store`]): a style's 3D model is made for the female or
//!   the male body. Where the same model exists for the other body, the kit's parts in the kit store
//!   are pointed at it while a person of that body wears it (ExtendedShops `src/fit/body_fit.cpp`,
//!   `fit_kit`, and `src/generated/rig_pairs.hpp`).
//!
//! Nothing of ExtendedShops' converter, installer, menus or shops is taken. Every function of the
//! game called here is checked against its first bytes before its first call, as ExtendedShops
//! checks them; the kit store's layout is the one its notes give for build 1.0.2.1, the build ROME
//! VI supports (its image size and the dresser's shared addresses match).

pub mod fit;
pub mod kits;
pub mod outfits;
pub mod store;

pub use kits::{Body, body_of_model, model_of_kit};
pub use outfits::Request;
