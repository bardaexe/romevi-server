// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's aim help on a server. The game system [`AIM_ASSIST`] turns it on or off for each
//! player; [`AimAssist`], a field of the features, carries the preset and the strength, the same for
//! everyone. The field is also the announcement: a server without it (protocol 42's first builds)
//! says nothing about aim help, and the player keeps their own.
use serde::{Deserialize, Serialize};

/// The game system's name.
pub const AIM_ASSIST: &str = "aim_assist";

/// The preset that leaves each player their own choices.
pub const PLAYERS_OWN: &str = "player";
/// The game's own presets.
pub const ASSISTED_FULL: &str = "assisted_full";
pub const ASSISTED_FREE_AIM: &str = "assisted_free_aim";
pub const FREE_AIM: &str = "free_aim";

/// The game's number for its lock-on mode without a lock.
pub const FREE_AIM_MODE: u8 = 2;
/// The game's presets with its number for each (its `SET_PLAYER_TARGETING_MODE`).
pub const MODES: [(&str, u8); 3] = [
    (ASSISTED_FULL, 0),
    (ASSISTED_FREE_AIM, 1),
    (FREE_AIM, FREE_AIM_MODE),
];

/// The whole strength, in percent.
pub const FULL_STRENGTH: u8 = 100;

/// The preset and the strength, as the server sends them.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AimAssist {
    /// [`PLAYERS_OWN`] or one of [`MODES`].
    pub preset: String,
    /// In percent, 0 to [`FULL_STRENGTH`].
    pub strength: u8,
}

/// What a game does with its aim help.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AimHelp {
    /// Nothing: the server says nothing of it.
    Untouched,
    /// No help at all.
    Off,
    /// The player's own choices, their strength scaled to this percent.
    Player { strength: u8 },
    /// The game's lock-on mode `mode` at this percent, whatever the player chose.
    Preset { mode: u8, strength: u8 },
}

/// What the server's words come to, with the game system `on` or off for this player. A preset this
/// game does not know is no help; more than the whole strength is the whole.
pub(super) fn help(said: Option<&AimAssist>, on: bool) -> AimHelp {
    let Some(said) = said else {
        return AimHelp::Untouched;
    };
    if !on {
        return AimHelp::Off;
    }
    let strength = said.strength.min(FULL_STRENGTH);
    if said.preset == PLAYERS_OWN {
        return AimHelp::Player { strength };
    }
    MODES
        .iter()
        .find(|(name, _)| *name == said.preset)
        .map_or(AimHelp::Off, |(_, mode)| AimHelp::Preset {
            mode: *mode,
            strength,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::{Features, SCHEMA};

    /// The help of a game told `system` and the field `said`.
    fn told(system: Option<bool>, said: Option<serde_json::Value>) -> AimHelp {
        let mut order = serde_json::json!({
            "schema": SCHEMA, "revision": 1, "mapRevealed": true, "places": {},
            "activities": false, "worldEvents": false, "systems": {}
        });
        if let Some(on) = system {
            order["systems"][AIM_ASSIST] = on.into();
        }
        if let Some(said) = said {
            order["aimAssist"] = said;
        }
        Features::parse(&order).unwrap().aim_help()
    }

    fn field(preset: &str, strength: u8) -> Option<serde_json::Value> {
        Some(serde_json::json!({"preset": preset, "strength": strength}))
    }

    #[test]
    fn a_server_without_the_field_leaves_the_help_alone() {
        for system in [None, Some(false), Some(true)] {
            assert_eq!(told(system, None), AimHelp::Untouched);
        }
    }

    #[test]
    fn off_is_off_whatever_the_preset() {
        for preset in [PLAYERS_OWN, ASSISTED_FULL, "magnetic"] {
            assert_eq!(told(Some(false), field(preset, 100)), AimHelp::Off);
            assert_eq!(told(None, field(preset, 100)), AimHelp::Off, "the default");
        }
    }

    #[test]
    fn on_is_the_preset_at_its_strength() {
        let on = |preset, strength| told(Some(true), field(preset, strength));
        assert_eq!(on(PLAYERS_OWN, 40), AimHelp::Player { strength: 40 });
        for (preset, mode) in MODES {
            assert_eq!(on(preset, 50), AimHelp::Preset { mode, strength: 50 });
        }
        assert_eq!(on("magnetic", 50), AimHelp::Off, "a preset of a later game");
        assert_eq!(on(PLAYERS_OWN, 250), AimHelp::Player { strength: 100 });
    }
}
