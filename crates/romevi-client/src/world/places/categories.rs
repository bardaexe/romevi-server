// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The categories of places the game's scripts list, and what the server's switches do with
//! each ([`GOVERNED`]). What a listed category means to the game is one constant,
//! [`LISTED_MEANS`]: held off the map (released while one of its switches is on, held while all
//! are off), or switched on (left listed while one of its switches is on, taken off the list
//! while all are off).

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

/// What a category on the game's lists means to the game. The native that lists one is
/// `_SET_HELD_LOCATION_CATEGORY(category, true)`, and two readings of it exist: the category
/// held off the map until it is taken off the list again, or the category's world system
/// switched on while it is listed. Both fit the name and the lists; only the game tells them
/// apart (in-game check: an ATM with `atms on`, then `atms off`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Listed {
    /// Listed is held: the places are gone while any thread lists the category.
    Held,
    /// Listed is switched on: the places work while a thread lists the category.
    #[allow(
        dead_code,
        reason = "chosen by LISTED_MEANS once the game shows it; the tests cover it until then"
    )]
    Enabled,
}

/// What a listed category means in this game build. Not yet seen in the game: [`Listed::Held`]
/// is how the framework has always read it. If a test in the game shows a cash machine working
/// with `atms off` and dead with `atms on`, this becomes [`Listed::Enabled`], which turns every
/// governed switch the other way round (shops, rentals, collectibles and the rest too).
pub(super) const LISTED_MEANS: Listed = Listed::Held;

impl Listed {
    /// Whether a governed category should be on the list, given whether one of its switches is
    /// on.
    pub(super) const fn listed_wanted(self, on: bool) -> bool {
        match self {
            Listed::Held => !on,
            Listed::Enabled => on,
        }
    }

    /// The log's word for taking the story's entries off the list.
    pub(super) const fn removing(self) -> &'static str {
        match self {
            Listed::Held => "releasing",
            Listed::Enabled => "switching off",
        }
    }

    /// The log's word for the story's entries taken off the list.
    pub(super) const fn removed(self) -> &'static str {
        match self {
            Listed::Held => "released",
            Listed::Enabled => "switched off",
        }
    }

    /// The log's word for the framework's own entry put on the list.
    pub(super) const fn adding(self) -> &'static str {
        match self {
            Listed::Held => "holding",
            Listed::Enabled => "switching on",
        }
    }

    /// The log's word for an entry of the story's left on the list.
    pub(super) const fn leaving(self) -> &'static str {
        match self {
            Listed::Held => "kept",
            Listed::Enabled => "left on",
        }
    }
}

/// Why a category the story lists is left there under [`Listed::Enabled`] when one of its
/// switches is on.
const SWITCH_ON: &str = "a switch of it is on";

/// Why a category with no switch is left as the story lists it under [`Listed::Enabled`].
const NO_SWITCH: &str = "it has no switch";

/// A category for the log: its name where known, and its hash.
pub(super) fn category(hash: u32) -> String {
    match NAMED.iter().find(|(known, _)| *known == hash) {
        Some((_, name)) => format!("{name} ({hash:08X})"),
        None => format!("{hash:08X}"),
    }
}

/// What is done with a category the story lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    /// Taken off the list, in the story's own scope.
    Release,
    /// Left listed: why.
    Keep(&'static str),
}

/// What is done with a category the story lists, under this build's [`LISTED_MEANS`].
pub(super) fn decide(category: u32, features: &Features) -> Decision {
    decide_as(LISTED_MEANS, category, features)
}

/// What is done with a category the story lists, when a listed category means `meaning`. A
/// governed one stays listed when [`Listed::listed_wanted`] says so; one with no switch is
/// released when listed means held, and left alone when it means switched on.
pub(super) fn decide_as(meaning: Listed, category: u32, features: &Features) -> Decision {
    let governed = GOVERNED
        .iter()
        .find(|governed| governed.category == category);
    match (governed, meaning) {
        (Some(governed), _) => {
            let on = governed.switches.iter().any(|switch| switch.on(features));
            match (meaning.listed_wanted(on), meaning) {
                (false, _) => Decision::Release,
                (true, Listed::Held) => Decision::Keep(governed.off),
                (true, Listed::Enabled) => Decision::Keep(SWITCH_ON),
            }
        }
        (None, Listed::Held) => Decision::Release,
        (None, Listed::Enabled) => Decision::Keep(NO_SWITCH),
    }
}

/// The categories the framework lists itself, under this build's [`LISTED_MEANS`].
pub(super) fn kept(features: &Features) -> Vec<u32> {
    kept_as(LISTED_MEANS, features)
}

/// The categories the framework lists itself when a listed category means `meaning`: every
/// governed one that [`Listed::listed_wanted`] wants listed. When listed means held, those whose
/// switches are all off; when it means switched on, those with a switch on, so a switch turned
/// on again works although the story's own entry was taken off.
pub(super) fn kept_as(meaning: Listed, features: &Features) -> Vec<u32> {
    GOVERNED
        .iter()
        .map(|governed| governed.category)
        .filter(|category| decide_as(meaning, *category, features) != Decision::Release)
        .collect()
}
