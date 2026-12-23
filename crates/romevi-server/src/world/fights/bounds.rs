// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The owner's rules of what a game may report of its player's shots and health.
use romevi_session::{Combat, Transform};

use crate::config::{Setting, Takes, Value, choice, place};
use crate::world::checks::Check;

use super::{DEFAULT_MAX_HEALTH, DEFAULT_REWIND_MS, MAX_REWIND_MS, REGEN_PER_SECOND};

/// The setting that says what a shot gets that does not match what the shooter's game shows.
pub(crate) const SHOT_CHECK: &str = "shot_check";
/// The setting that says whether weapons the server did not give count.
pub(crate) const FROM_GAME: &str = "weapons_from_game";
const FROM_GAME_WORDS: &[&str] = &["on", "log", "off"];
/// The setting that says what a health above its limits gets.
pub(crate) const HEALTH_CHECK: &str = "player_health_check";
pub(crate) const MAX_HEALTH: &str = "player_max_health";
pub(crate) const REGEN: &str = "health_regen_from_game";
/// The most health a second `health_regen_from_game` takes.
const MAX_REGEN: f64 = 100.0;

/// The settings of fights.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "hit_rewind_ms",
        place("combat", "hit_rewind_ms"),
        Takes::Whole(0, MAX_REWIND_MS as u64, " milliseconds"),
        Value::Whole(DEFAULT_REWIND_MS as u64),
        module_path!(),
    ),
    Setting::live(
        SHOT_CHECK,
        place("combat", "shot_check"),
        Check::TAKES,
        Value::Word("log"),
        module_path!(),
    ),
    Setting::live(
        FROM_GAME,
        place("combat", "weapons_from_game"),
        Takes::Choice(FROM_GAME_WORDS),
        Value::Word("on"),
        module_path!(),
    ),
    Setting::live(
        HEALTH_CHECK,
        place("combat", "player_health_check"),
        Check::TAKES,
        Value::Word("log"),
        module_path!(),
    ),
    Setting::live(
        MAX_HEALTH,
        place("combat", "player_max_health"),
        Takes::Whole(1, u16::MAX as u64, ""),
        Value::Whole(DEFAULT_MAX_HEALTH as u64),
        module_path!(),
    ),
    Setting::live(
        REGEN,
        place("combat", "health_regen_from_game"),
        Takes::Number(0.0, MAX_REGEN, " a second"),
        Value::Number(REGEN_PER_SECOND as f64),
        module_path!(),
    ),
];

/// The owner's rules of the shots games report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShotRules {
    /// What a shot gets whose weapon was not in the shooter's hand, or that left away from them.
    pub(crate) check: Check,
    /// What a shot gets with a weapon the server did not give.
    pub(crate) from_game: Check,
}

impl Default for ShotRules {
    fn default() -> Self {
        Self {
            check: Check::default(),
            from_game: Check::Off,
        }
    }
}

/// What `weapons_from_game` set to `word` does with a weapon the server did not give.
pub(crate) fn from_game_check(word: &str) -> Option<Check> {
    match choice(FROM_GAME_WORDS, word)? {
        "on" => Some(Check::Off),
        "log" => Some(Check::Log),
        _ => Some(Check::Refuse),
    }
}

/// The owner's rules of the health games report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HealthRules {
    /// What a health above its limits gets.
    pub(crate) check: Check,
    /// The most a player's maximum may be.
    pub(crate) most: u16,
    /// How fast a game may report health coming back, a second.
    pub(crate) regen: f32,
}

impl Default for HealthRules {
    fn default() -> Self {
        Self {
            check: Check::default(),
            most: DEFAULT_MAX_HEALTH as u16,
            regen: REGEN_PER_SECOND,
        }
    }
}

/// `pose` with its health at most its maximum, and that at most `most`; none when it is so
/// already. A game that does not say its maximum (0) has the health held to `most`.
pub(crate) fn within_health(pose: Transform, most: u16) -> Option<Transform> {
    let combat = pose.combat()?;
    let max_health = combat.max_health.min(most);
    let ceiling = if max_health == 0 { most } else { max_health };
    let health = combat.health.min(ceiling);
    if (health, max_health) == (combat.health, combat.max_health) {
        return None;
    }
    pose.with_combat(Some(Combat {
        health,
        max_health,
        ..combat
    }))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(health: u16, max_health: u16) -> Transform {
        Transform::new([0.0; 3], 0.0)
            .unwrap()
            .with_combat(Some(Combat {
                weapon: 0,
                health,
                max_health,
                aim: None,
            }))
            .unwrap()
    }

    #[test]
    fn a_health_is_at_most_its_maximum_and_that_at_most_the_owner_s() {
        let held = |health, max| {
            within_health(pose(health, max), 200)
                .and_then(|pose| pose.combat())
                .map(|combat| (combat.health, combat.max_health))
        };
        assert_eq!(held(200, 200), None);
        assert_eq!(held(0, 0), None);
        assert_eq!(held(250, 200), Some((200, 200)));
        assert_eq!(held(5000, 5000), Some((200, 200)));
        assert_eq!(held(150, 5000), Some((150, 200)));
        assert_eq!(held(900, 0), Some((200, 0)));
    }

    #[test]
    fn weapons_from_the_game_count_unless_the_owner_says_otherwise() {
        assert_eq!(ShotRules::default().from_game, Check::Off);
        assert_eq!(from_game_check("on"), Some(Check::Off));
        assert_eq!(from_game_check("log"), Some(Check::Log));
        assert_eq!(from_game_check("off"), Some(Check::Refuse));
        assert_eq!(from_game_check("refuse"), None);
    }
}
