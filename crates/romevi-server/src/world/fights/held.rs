// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapon in a player's hand as resources hear it (`player:GetHeldWeapon`,
//! `Player.OnHeldWeaponChanged`): their game's word in every sync (`Combat::weapon`), kept, and
//! a change told at most [`HELD_CHANGES_A_SECOND`] times a second. A game that changes faster is
//! not told change by change: the newest value is told once the allowance has room again. Pure:
//! the world's rules (`rules/held.rs`) call it with the time.

use std::time::Instant;

use romevi_session::resource::Event;
use serde_json::json;

use crate::world::allowance::Allowance;

/// The event resources hear when the weapon in a player's hand changed
/// (`Player.OnHeldWeaponChanged`).
pub(crate) const PLAYER_HELD_WEAPON_CHANGED: &str = "romevi:playerHeldWeaponChanged";
/// Changes of the weapon in hand told a second, at most: a person picks a weapon a few times a
/// second at the fastest, so a game reporting more cannot make the hooks run at its sync rate.
pub(crate) const HELD_CHANGES_A_SECOND: f32 = 4.0;
/// Changes told at once after a quiet while: a quick pick through the wheel is told whole.
pub(crate) const HELD_CHANGES_BURST: f32 = 4.0;

/// What the server keeps of the weapon in one player's hand since their spawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Held {
    /// What their game reported last; none for 0 (no weapon, or not known).
    kept: Option<u32>,
    /// What the resources were told last: the first report, or the last change told.
    told: Option<u32>,
    /// How many more changes may be told now.
    allowance: Allowance,
}

impl Held {
    /// What their game reported last; none when it reported no weapon.
    pub(crate) fn weapon(&self) -> Option<u32> {
        self.kept
    }
}

/// Their game reports `weapon` in hand at `now`. The first report (`held` is none) is the
/// starting point and is not told; after it, a change from what was told last comes back as
/// (weapon, previous) when the allowance has room, and otherwise waits for a later report.
pub(crate) fn report(
    held: &mut Option<Held>,
    weapon: u32,
    now: Instant,
) -> Option<(Option<u32>, Option<u32>)> {
    let weapon = (weapon != 0).then_some(weapon);
    let Some(held) = held else {
        *held = Some(Held {
            kept: weapon,
            told: weapon,
            allowance: Allowance::full(HELD_CHANGES_BURST, now),
        });
        return None;
    };
    held.kept = weapon;
    if held.kept == held.told
        || !held
            .allowance
            .take((HELD_CHANGES_A_SECOND, HELD_CHANGES_BURST), now)
    {
        return None;
    }
    let previous = std::mem::replace(&mut held.told, weapon);
    Some((weapon, previous))
}

/// What `Player.OnHeldWeaponChanged` hears: `player` holds `weapon` now, `previous` before.
pub(crate) fn held_event(player: u64, weapon: Option<u32>, previous: Option<u32>) -> Option<Event> {
    Event::new(
        PLAYER_HELD_WEAPON_CHANGED,
        vec![json!(player), json!(weapon), json!(previous)],
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_first_report_is_the_start_and_a_change_tells_the_one_before() {
        let now = Instant::now();
        let mut held = None;
        assert_eq!(report(&mut held, 7, now), None);
        assert_eq!(held.map(|held| held.weapon()), Some(Some(7)));
        assert_eq!(report(&mut held, 7, now), None, "the same again");
        assert_eq!(report(&mut held, 9, now), Some((Some(9), Some(7))));
        assert_eq!(
            report(&mut held, 0, now),
            Some((None, Some(9))),
            "0 is none"
        );
        assert_eq!(held.map(|held| held.weapon()), Some(None));
    }

    #[test]
    fn quick_flips_are_told_within_the_allowance_and_the_last_one_after() {
        let start = Instant::now();
        let mut held = None;
        report(&mut held, 1, start);
        let mut told = Vec::new();
        for flip in 0..40u32 {
            let now = start + Duration::from_millis(u64::from(flip) * 24);
            told.extend(report(&mut held, 2 + flip % 2, now));
        }
        told.extend(report(&mut held, 5, start + Duration::from_millis(990)));
        let most = (HELD_CHANGES_BURST + HELD_CHANGES_A_SECOND) as usize;
        assert!(told.len() <= most, "{} told in a second", told.len());
        // The newest is told once there is room again, and only once.
        let later = start + Duration::from_secs(2);
        told.extend(report(&mut held, 5, later));
        assert_eq!(report(&mut held, 5, later), None);
        assert_eq!(told.last().map(|change| change.0), Some(Some(5)));
        // Each change's previous is what was told before it.
        let mut before = Some(1);
        for (weapon, previous) in told {
            assert_eq!(previous, before);
            before = weapon;
        }
    }

    #[test]
    fn the_event_names_the_player_and_both_weapons() {
        let event = held_event(4, Some(9), None).unwrap();
        assert_eq!(event.name, PLAYER_HELD_WEAPON_CHANGED);
        assert_eq!(event.args, [json!(4), json!(9), serde_json::Value::Null]);
    }
}
