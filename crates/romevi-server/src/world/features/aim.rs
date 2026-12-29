// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's aim help: which of its presets and how strong, for the players whose game system
//! `aim_assist` is on. Both are the server's, the same for everyone; the switch itself is a game
//! system like the others, so a resource may lay it over the owner's for a player or a bucket.
use std::collections::BTreeMap;

use romevi_session::features::aim::{
    ASSISTED_FREE_AIM, ASSISTED_FULL, FREE_AIM, FULL_STRENGTH, PLAYERS_OWN,
};

use crate::config::{Setting, Takes, Value, choice, place};

/// The settings' console names.
const PRESET: &str = "aim_assist_preset";
const STRENGTH: &str = "aim_assist_strength";
/// The presets an owner may name.
const PRESETS: [&str; 4] = [PLAYERS_OWN, ASSISTED_FULL, ASSISTED_FREE_AIM, FREE_AIM];

pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        PRESET,
        place(super::GAME, PRESET),
        Takes::Choice(&PRESETS),
        Value::Word(PLAYERS_OWN),
        module_path!(),
    ),
    Setting::live(
        STRENGTH,
        place(super::GAME, STRENGTH),
        Takes::Whole(0, FULL_STRENGTH as u64, " percent"),
        Value::Whole(FULL_STRENGTH as u64),
        module_path!(),
    ),
];

/// The preset and the strength as the owner set them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AimAssist {
    preset: &'static str,
    /// In percent.
    strength: u8,
}

impl AimAssist {
    /// From the convars; what is not set, or not one of the values, is its default.
    pub(super) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let strength = convars
            .get(STRENGTH)
            .and_then(|value| value.trim().parse::<u8>().ok())
            .filter(|percent| *percent <= FULL_STRENGTH);
        Self {
            preset: convars
                .get(PRESET)
                .and_then(|value| choice(&PRESETS, value))
                .unwrap_or(PLAYERS_OWN),
            strength: strength.unwrap_or(FULL_STRENGTH),
        }
    }

    /// As the games are told.
    pub(super) fn sent(self) -> romevi_session::features::aim::AimAssist {
        romevi_session::features::aim::AimAssist {
            preset: self.preset.to_owned(),
            strength: self.strength,
        }
    }
}

#[cfg(test)]
mod tests {
    use romevi_session::Order;
    use romevi_session::features::aim::{AIM_ASSIST, AimHelp, MODES};

    use super::super::{Features, Overrides, overridable};
    use super::*;

    fn features(pairs: &[(&str, &str)]) -> Features {
        let convars = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        Features::from_convars(&convars.collect())
    }

    /// What a game sent `features` does.
    fn help(features: &Features) -> AimHelp {
        match features.order(1) {
            Order::Features(order) => order.aim_help(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn nobody_has_help_unless_the_owner_turns_it_on() {
        assert_eq!(help(&Features::default()), AimHelp::Off);
        let own = AimHelp::Player { strength: 100 };
        assert_eq!(help(&features(&[("aim_assist", "on")])), own);
        let default = |name| crate::world::default_of(name);
        assert_eq!(default(AIM_ASSIST).as_deref(), Some("off"));
        assert_eq!(default(PRESET).as_deref(), Some("player"));
        assert_eq!(default(STRENGTH).as_deref(), Some("100"));
    }

    #[test]
    fn each_preset_goes_out_at_its_strength() {
        for (preset, mode) in MODES {
            let set = features(&[("aim_assist", "on"), (PRESET, preset), (STRENGTH, "50")]);
            assert_eq!(help(&set), AimHelp::Preset { mode, strength: 50 });
        }
        // Not one of the values: the defaults.
        let odd = features(&[("aim_assist", "on"), (PRESET, "sticky"), (STRENGTH, "101")]);
        assert_eq!(help(&odd), AimHelp::Player { strength: 100 });
    }

    #[test]
    fn the_reader_refuses_what_is_no_preset_and_no_percent() {
        let check = |name: &str, value: &str| crate::world::setting(name).unwrap().check(value);
        for preset in PRESETS {
            assert!(check(PRESET, preset).is_ok(), "{preset}");
        }
        assert!(check(PRESET, "sticky").is_err());
        assert!(check(STRENGTH, "0").is_ok() && check(STRENGTH, "100").is_ok());
        assert!(check(STRENGTH, "101").is_err());
    }

    #[test]
    fn a_resource_s_word_for_a_player_lies_over_the_owner_s() {
        let name = overridable(AIM_ASSIST).unwrap();
        let owner = features(&[(PRESET, "assisted_full")]);
        assert_eq!(help(&owner), AimHelp::Off);
        let on = help(&owner.with(&Overrides::from([(name, true)])));
        assert_eq!(
            on,
            AimHelp::Preset {
                mode: 0,
                strength: 100
            }
        );
        let owner = features(&[("aim_assist", "on")]);
        let off = help(&owner.with(&Overrides::from([(name, false)])));
        assert_eq!(off, AimHelp::Off);
    }
}
