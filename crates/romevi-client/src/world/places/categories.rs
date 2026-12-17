// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The categories of places the game's scripts hold, and what the server's switches do with
//! each.

use romevi_session::features::Features;

/// Place categories the game's scripts hold, by hash.
pub(super) const ATMS: u32 = 0x1C7A_8485;

pub(super) const SHOPS: u32 = 0x3BCF_3E4C;

pub(super) const REAL_ESTATE: u32 = 0x8A6A_62BF;

/// The categories whose names are known, for the log.
pub(super) const NAMED: [(u32, &str); 6] = [
    (ATMS, "atms"),
    (SHOPS, "shops"),
    (0x9E20_C73C, "collectibles"),
    (0x84ED_18E1, "stunts"),
    (0x602F_31AB, "basketball"),
    (REAL_ESTATE, "realestate"),
];

/// The place switches that are shops: the game's one shop category is released when any is on.
pub(super) const SHOP_TYPES: [&str; 9] = [
    "gun_shops",
    "clothing_shops",
    "barbers",
    "tattoo_shops",
    "pawn_shops",
    "jewelry_stores",
    "convenience_stores",
    "liquor_stores",
    "mod_shops",
];

/// A category for the log: its name where known, and its hash.
pub(super) fn category(hash: u32) -> String {
    match NAMED.iter().find(|(known, _)| *known == hash) {
        Some((_, name)) => format!("{name} ({hash:08X})"),
        None => format!("{hash:08X}"),
    }
}

/// What is done with a category the story holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Release,
    /// Left as the story has it: the switch that is off.
    Keep(&'static str),
}

/// Release every category the story holds, except one whose switch is off.
pub(super) fn decide(category: u32, features: &Features) -> Decision {
    let switch = |on: bool, off: &'static str| {
        if on {
            Decision::Release
        } else {
            Decision::Keep(off)
        }
    };
    match category {
        ATMS => switch(features.place("atms"), "atms off"),
        REAL_ESTATE => switch(features.place("real_estate"), "real_estate off"),
        SHOPS => switch(
            SHOP_TYPES.iter().any(|name| features.place(name)),
            "every shop switch off",
        ),
        _ => Decision::Release,
    }
}
