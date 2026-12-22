// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Ammunition: the server holds every player's rounds, by ammunition type, the clip and the reserve
//! together ([`Pouch`]).
//!
//! **The server's count is never below an honest game's.** Rounds are added here first and then
//! ordered to the game (`Order::Ammo`); they are spent in the game first and then reported
//! (`fight.shot`, `blast.projectile`). So a game never waits for the server to fire, and no shot it
//! makes is without a round here. Orders say how many more or fewer, never a total: shots on their
//! way are in the game's count and not yet in this one. Rounds the server takes away may be with
//! shots for a moment more.
//!
//! - **What a weapon takes** is the game's word (`ammo.type`), said before its first shot; once the
//!   games of [`AGREED`] accounts say the same, theirs is everyone's ([`Types`]).
//! - **What the game's own world gives** (`ammo.gained`) is kept when it is a given weapon's first
//!   load or a fallen person's ([`FROM_PED`]); anything else is put to the resources
//!   (`Player.OnAmmoChanging`) and taken back unless one agrees.
//! - **What the game loses** (`ammo.report`) is taken over once it stood for a while.
//! - **Vehicles**: a weapon of a vehicle has no end of rounds until a resource sets a number
//!   (`vehicle:SetWeaponAmmo`), which the server counts down.
//! - **Kept** with the account on this server, and there again at the next visit. A death, a spawn
//!   and another routing bucket change nothing.
mod pouch;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use romevi_session::PlayerId;
use romevi_session::order::{Ammo, Order};
use romevi_session::resource::Event;
use serde_json::json;

pub(crate) use pouch::{MAX_ROUNDS, Pouch, Trigger};

/// Accounts whose games say the same of a weapon before it holds for every game.
const AGREED: usize = 3;
/// Weapons whose types are kept.
const MOST_WEAPONS: usize = 1024;
/// The most rounds a weapon given without a number brings: the game's own first load. What the
/// game gives has not been read in the game yet.
pub(crate) const FIRST_LOAD: u32 = 300;
/// How long after a weapon is given its first load comes.
pub(crate) const LOAD_WITHIN: Duration = Duration::from_secs(10);
/// The most rounds a fallen person's weapon leaves, once a person. What the game hands out has
/// not been read in the game yet.
pub(crate) const FROM_PED: u32 = 60;
/// A fallen person's rounds are picked up within this of them, in metres.
pub(crate) const PED_REACH: f32 = 10.0;
/// The most rounds one gain asks for.
pub(crate) const MOST_GAINED: u32 = 1_000;
/// How often a player's rounds are kept while they fire.
pub(crate) const KEEP_EVERY: Duration = Duration::from_secs(10);
/// How many reports of one pull are one round: the pellets of a shotgun, and the few people one
/// bullet of another weapon goes through.
pub(crate) const PELLETS: u8 = 16;
pub(crate) const PASSES: u8 = 3;

/// Told when rounds changed other than by a shot: `{ ammo, old, new, cause }`.
pub(crate) const AMMO_CHANGED: &str = "romevi:ammoChanged";

/// Why rounds changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// A resource.
    Script,
    /// The game's own world gave them, and they were kept.
    Gain,
}

impl Cause {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Script => "script",
            Self::Gain => "gain",
        }
    }
}

/// Rounds a game's own world gave its player, put to the resources (`Player.OnAmmoChanging`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gain {
    pub(crate) player: PlayerId,
    pub(crate) ammo: u32,
    pub(crate) rounds: u32,
    /// The player's rounds before.
    pub(crate) old: u32,
}

/// What each weapon takes, by the accounts whose games said so.
#[derive(Debug, Default)]
pub(crate) struct Types(BTreeMap<u32, BTreeMap<u32, BTreeSet<String>>>);

impl Types {
    /// The game of `account` says `weapon` takes `ammo`.
    pub(crate) fn said(&mut self, weapon: u32, ammo: u32, account: &str) {
        if self.0.len() >= MOST_WEAPONS && !self.0.contains_key(&weapon) {
            return;
        }
        let words = self.0.entry(weapon).or_default();
        // An account has one word a weapon: its last.
        for accounts in words.values_mut() {
            accounts.remove(account);
        }
        words.retain(|_, accounts| !accounts.is_empty());
        words.entry(ammo).or_default().insert(account.to_owned());
    }

    /// What `weapon` takes when enough accounts agree; the most said when several do.
    pub(crate) fn agreed(&self, weapon: u32) -> Option<u32> {
        self.0
            .get(&weapon)?
            .iter()
            .filter(|(_, accounts)| accounts.len() >= AGREED)
            .max_by_key(|(_, accounts)| accounts.len())
            .map(|(ammo, _)| *ammo)
    }
}

/// The order for rounds of type `ammo`, `by` more or fewer.
pub(crate) fn by_type(ammo: u32, by: i64) -> Order {
    Order::Ammo(Ammo {
        types: vec![(ammo, whole(by))],
        ..Ammo::default()
    })
}

/// The order for rounds of what `weapon` takes, `by` more or fewer.
pub(crate) fn by_weapon(weapon: u32, by: i64) -> Order {
    Order::Ammo(Ammo {
        weapons: vec![(weapon, whole(by))],
        ..Ammo::default()
    })
}

/// The order that starts a session: nothing but `rounds`.
pub(crate) fn opening(rounds: &[(u32, u32)]) -> Order {
    let types = rounds
        .iter()
        .map(|(ammo, rounds)| (*ammo, whole(i64::from(*rounds))));
    Order::Ammo(Ammo {
        fresh: true,
        types: types.collect(),
        ..Ammo::default()
    })
}

fn whole(rounds: i64) -> i32 {
    let most = i64::from(MAX_ROUNDS);
    rounds.clamp(-most, most) as i32
}

/// [`AMMO_CHANGED`] of `player`.
pub(crate) fn changed(
    player: PlayerId,
    ammo: u32,
    (old, new): (u32, u32),
    cause: Cause,
) -> Option<(u64, Event)> {
    let body = json!({"ammo": ammo, "old": old, "new": new, "cause": cause.name()});
    let event = Event::new(AMMO_CHANGED, vec![body]).ok()?;
    (old != new).then_some((player.get(), event))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weapon_s_type_is_what_enough_accounts_say() {
        let mut types = Types::default();
        for account in ["one", "two"] {
            types.said(1, 9, account);
        }
        types.said(1, 0, "three");
        assert_eq!(types.agreed(1), None);
        types.said(1, 9, "three");
        assert_eq!(types.agreed(1), Some(9));
        // One word an account: three of one game are one.
        for ammo in [5, 6, 7] {
            types.said(2, ammo, "one");
        }
        assert_eq!(types.agreed(2), None);
        assert_eq!(types.0[&2].len(), 1);
    }
}
