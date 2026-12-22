// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The categories of places the game's scripts hold, and what the server's switches do with
//! each: released while one of its switches is on, held while all are off ([`GOVERNED`]).

use romevi_session::features::Features;

/// Place categories the game's scripts hold, by hash. The names are ours: each was matched by
/// hashing the word, and only the named ones are governed by a switch.
pub(super) const ATMS: u32 = 0x1C7A_8485;

pub(super) const SHOPS: u32 = 0x3BCF_3E4C;

pub(super) const REAL_ESTATE: u32 = 0x8A6A_62BF;

pub(super) const COLLECTIBLES: u32 = 0x9E20_C73C;

pub(super) const STUNTS: u32 = 0x84ED_18E1;

pub(super) const BASKETBALL: u32 = 0x602F_31AB;

/// The two categories of the activities' locations.
pub(super) const ACTIVITY_LOCATIONS: u32 = 0xBD25_851A;
pub(super) const ACTIVITY_LOCATION: u32 = 0x9559_B6BD;

pub(super) const PHOTO_OPS: u32 = 0xACEB_78B8;

/// The game's scooter rentals.
pub(super) const RENTALS: u32 = 0x2C71_251F;
/// The game's own personal vehicles (the hash of "playervehicles"). What holding it takes away
/// in free roam (calling one, its place on the map) needs checking in the game.
pub(super) const PLAYER_VEHICLES: u32 = 0xC7C9_27AF;

/// The categories whose names are known, for the log.
pub(super) const NAMED: [(u32, &str); 11] = [
    (ATMS, "atms"),
    (SHOPS, "shops"),
    (COLLECTIBLES, "collectibles"),
    (STUNTS, "stunts"),
    (BASKETBALL, "basketball"),
    (REAL_ESTATE, "realestate"),
    (ACTIVITY_LOCATIONS, "activitylocations"),
    (ACTIVITY_LOCATION, "activitylocation"),
    (PHOTO_OPS, "photoops"),
    (RENTALS, "rentals"),
    (PLAYER_VEHICLES, "playervehicles"),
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

/// A switch of the server's features.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    /// A place type, by its setting's name.
    Place(&'static str),
    /// A game system, by its setting's name.
    System(&'static str),
    /// The game's activities.
    Activities,
}

impl Switch {
    fn on(self, features: &Features) -> bool {
        match self {
            Switch::Place(name) => features.place(name),
            Switch::System(name) => features.system(name),
            Switch::Activities => features.activities,
        }
    }
}

/// [`SHOP_TYPES`] as switches.
const SHOP_SWITCHES: [Switch; SHOP_TYPES.len()] = {
    let mut list = [Switch::Activities; SHOP_TYPES.len()];
    let mut shop = 0;
    while shop < SHOP_TYPES.len() {
        list[shop] = Switch::Place(SHOP_TYPES[shop]);
        shop += 1;
    }
    list
};

/// A category the server's switches govern: released (and not held by the framework) while any
/// of its switches is on; held while all are off, with the reason the log gives.
pub(super) struct Governed {
    pub(super) category: u32,
    pub(super) switches: &'static [Switch],
    pub(super) off: &'static str,
}

/// Every governed category. The others the story holds have no switch and are released.
pub(super) const GOVERNED: [Governed; 11] = [
    Governed {
        category: ATMS,
        switches: &[Switch::Place("atms")],
        off: "atms off",
    },
    Governed {
        category: SHOPS,
        switches: &SHOP_SWITCHES,
        off: "every shop switch off",
    },
    Governed {
        category: REAL_ESTATE,
        switches: &[Switch::Place("real_estate")],
        off: "real_estate off",
    },
    Governed {
        category: ACTIVITY_LOCATIONS,
        switches: &[Switch::Activities],
        off: "activities off",
    },
    Governed {
        category: ACTIVITY_LOCATION,
        switches: &[Switch::Activities],
        off: "activities off",
    },
    Governed {
        category: BASKETBALL,
        switches: &[Switch::Activities],
        off: "activities off",
    },
    Governed {
        category: COLLECTIBLES,
        switches: &[Switch::System("collectibles")],
        off: "collectibles off",
    },
    Governed {
        category: STUNTS,
        switches: &[Switch::System("stunt_jumps")],
        off: "stunt_jumps off",
    },
    Governed {
        category: PHOTO_OPS,
        switches: &[Switch::System("photo_ops")],
        off: "photo_ops off",
    },
    Governed {
        category: RENTALS,
        switches: &[Switch::System("rentals")],
        off: "rentals off",
    },
    Governed {
        category: PLAYER_VEHICLES,
        switches: &[Switch::System("personal_vehicles")],
        off: "personal_vehicles off",
    },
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
    /// Left held: the switch that is off.
    Keep(&'static str),
}

/// Release every category, except one whose switches are all off ([`GOVERNED`]).
pub(super) fn decide(category: u32, features: &Features) -> Decision {
    match GOVERNED
        .iter()
        .find(|governed| governed.category == category)
    {
        Some(governed) if !governed.switches.iter().any(|switch| switch.on(features)) => {
            Decision::Keep(governed.off)
        }
        _ => Decision::Release,
    }
}

/// The categories the framework holds itself: every governed one whose switches are all off.
pub(super) fn kept(features: &Features) -> Vec<u32> {
    GOVERNED
        .iter()
        .map(|governed| governed.category)
        .filter(|category| decide(*category, features) != Decision::Release)
        .collect()
}
