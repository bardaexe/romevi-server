// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game systems that go by another one while nothing sets them: what lies in the stores, in
//! the cash registers and in the safes is part of the items the game lays out in its world, so
//! each follows `world_loot` until the owner or a resource says otherwise for it alone. The
//! games are told each as it is to be; that one follows is known here only.

use std::collections::BTreeMap;

use super::{Overrides, SYSTEMS};
use crate::config::registry::same_text;

/// The system the others follow.
pub(crate) const LEADER: &str = "world_loot";
/// The systems that follow it.
pub(crate) const FOLLOWERS: [&str; 5] = [
    "gun_shop_loot",
    "jewelry_store_loot",
    "shop_loot",
    "register_loot",
    "safe_loot",
];

/// Whether `name` follows [`LEADER`] while nothing sets it.
pub(crate) const fn follows(name: &str) -> bool {
    let mut index = 0;
    while index < FOLLOWERS.len() {
        if same_text(FOLLOWERS[index], name) {
            return true;
        }
        index += 1;
    }
    false
}

/// Which of [`FOLLOWERS`] something set, in its order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OnTheirOwn([bool; FOLLOWERS.len()]);

impl OnTheirOwn {
    /// The ones the owner set to a switch.
    pub(super) fn of(convars: &BTreeMap<String, String>) -> Self {
        Self(FOLLOWERS.map(|name| {
            convars
                .get(name)
                .and_then(|value| crate::config::switch(value))
                .is_some()
        }))
    }

    /// These, and the ones `overrides` set.
    pub(super) fn with(self, overrides: &Overrides) -> Self {
        let mut index = 0;
        Self(self.0.map(|own| {
            let set = own || overrides.contains_key(FOLLOWERS[index]);
            index += 1;
            set
        }))
    }

    /// `systems` (one per [`SYSTEMS`]) with every follower nothing set as [`LEADER`] is.
    pub(super) fn follow(self, mut systems: [bool; SYSTEMS.len()]) -> [bool; SYSTEMS.len()] {
        let at = |name: &str| SYSTEMS.iter().position(|(known, _)| *known == name);
        let Some(leader) = at(LEADER).map(|at| systems[at]) else {
            return systems;
        };
        for (name, own) in FOLLOWERS.iter().zip(self.0) {
            if let Some(at) = at(name).filter(|_| !own) {
                systems[at] = leader;
            }
        }
        systems
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Features, Overrides};
    use super::*;

    fn owner(pairs: &[(&str, &str)]) -> Features {
        let convars = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Features::from_convars(&convars)
    }

    fn on(features: &Features) -> Vec<&'static str> {
        std::iter::once(LEADER)
            .chain(FOLLOWERS)
            .filter(|name| features.switch(name) == Some(true))
            .collect()
    }

    #[test]
    fn left_out_each_follows_world_loot() {
        assert_eq!(on(&owner(&[])).len(), 1 + FOLLOWERS.len());
        assert!(on(&owner(&[("world_loot", "off")])).is_empty());
        // Something that is no switch is as good as left out.
        let odd = owner(&[("world_loot", "off"), ("safe_loot", "some")]);
        assert!(on(&odd).is_empty());
    }

    #[test]
    fn set_each_decides_for_its_place_alone() {
        let jewelers = owner(&[("world_loot", "off"), ("jewelry_store_loot", "on")]);
        assert_eq!(on(&jewelers), ["jewelry_store_loot"]);
        let bare = owner(&[("gun_shop_loot", "off")]);
        assert_eq!(bare.switch("gun_shop_loot"), Some(false));
        assert_eq!(on(&bare).len(), FOLLOWERS.len());
    }

    #[test]
    fn a_resource_s_rule_counts_for_its_place_and_the_rest_follow() {
        let closed = owner(&[("world_loot", "off")]);
        // One jeweler's robbery opened for a while.
        let robbery = closed.with(&Overrides::from([("jewelry_store_loot", true)]));
        assert_eq!(on(&robbery), ["jewelry_store_loot"]);
        // The rule taken back: as the owner has it.
        assert_eq!(closed.with(&Overrides::new()), closed);
        // `world_loot` turned on for one player takes along what nobody set.
        let theirs = owner(&[("world_loot", "off"), ("safe_loot", "off")])
            .with(&Overrides::from([("world_loot", true)]));
        assert_eq!(on(&theirs).len(), FOLLOWERS.len());
        assert_eq!(theirs.switch("safe_loot"), Some(false));
    }

    #[test]
    fn each_is_a_system_with_no_default_of_its_own() {
        for name in FOLLOWERS {
            assert!(SYSTEMS.contains(&(name, true)), "{name}");
            assert!(follows(name));
            assert_eq!(crate::world::default_of(name), None, "{name}");
            let setting = crate::world::setting(name).unwrap();
            assert_eq!(setting.place.to_string(), format!("game.{name}"));
            assert!(setting.check("off").is_ok() && setting.check("follow").is_err());
        }
        assert!(!follows(LEADER));
        assert_eq!(crate::world::default_of(LEADER).as_deref(), Some("on"));
    }
}
