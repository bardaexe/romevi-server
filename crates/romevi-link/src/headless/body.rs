// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless player's body as a game would report it: its health and armour, whether it is
//! dead, the weapon in its hand and the rounds for it. The server's orders change it, as they
//! change the player's character in a game; nothing here decides damage.

use romevi_session::entity::player_flag;
use romevi_session::order::{Ammo, Damage};
use romevi_session::packet::ToServer;
use romevi_session::{Combat, Order, PlayerId};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// A headless player's full health, in the game's units: what the server assumes of a player
/// whose game has not said.
pub const FULL_HEALTH: u16 = 200;
/// The rounds a weapon given without a number of rounds comes with, as a game's own first load.
pub const FIRST_LOAD: u32 = 30;
/// How long after a weapon was given its first load is told, when no rounds were ordered for it
/// meanwhile: the order for them may come after the weapon's.
pub const LOAD_WAIT: Duration = Duration::from_secs(1);

/// How long the dead are limp in the air, on their way to the ground, before they only lie there: a
/// guess, as a headless player has no ground to fall on.
pub const FALLS: Duration = Duration::from_secs(2);

/// A headless player's health, armour and weapon.
#[derive(Clone, Debug)]
pub(super) struct Body {
    health: u16,
    armour: f32,
    dead: bool,
    /// When it died, until it is spawned again.
    died: Option<Duration>,
    /// The server holds it where it is (`player:SetFrozen`).
    frozen: bool,
    /// The weapon in its hand; 0 for none.
    weapon: u32,
    /// Rounds by ammunition type. With no game to ask, each weapon takes a type of its own,
    /// numbered as the weapon.
    rounds: BTreeMap<u32, u32>,
    /// The weapons whose type the server was told.
    told: BTreeSet<u32>,
    /// The weapons it was given and that were not taken since: each comes with a first load once.
    given: BTreeSet<u32>,
    /// A weapon just given, whose first load is told at this time unless rounds come before.
    load: Option<(u32, Duration)>,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            health: FULL_HEALTH,
            armour: 0.0,
            dead: false,
            died: None,
            frozen: false,
            weapon: 0,
            rounds: BTreeMap::new(),
            told: BTreeSet::new(),
            given: BTreeSet::new(),
            load: None,
        }
    }
}

impl Body {
    pub(super) fn dead(&self) -> bool {
        self.dead
    }

    /// Whether at `now` it is falling dead, limp as a game's character is.
    pub(super) fn falls(&self, now: Duration) -> bool {
        self.died
            .is_some_and(|died| now.saturating_sub(died) < FALLS)
    }

    /// Whether it cannot move by itself: dead, or frozen by a resource.
    pub(super) fn held(&self) -> bool {
        self.dead || self.frozen
    }

    pub(super) fn health(&self) -> u16 {
        self.health
    }

    pub(super) fn armour(&self) -> f32 {
        self.armour
    }

    /// The weapon in its hand; 0 for none.
    pub(super) fn weapon(&self) -> u32 {
        self.weapon
    }

    /// The rounds for the weapon in its hand.
    pub(super) fn loaded(&self) -> u32 {
        self.rounds.get(&self.weapon).copied().unwrap_or(0)
    }

    /// One round of the weapon in its hand is fired.
    pub(super) fn fire(&mut self) {
        if let Some(rounds) = self.rounds.get_mut(&self.weapon) {
            *rounds = rounds.saturating_sub(1);
        }
    }

    /// What its pose says of it, aiming at `aim`.
    pub(super) fn combat(&self, aim: Option<[f32; 3]>) -> Combat {
        Combat {
            weapon: self.weapon,
            health: self.health,
            max_health: FULL_HEALTH,
            aim,
        }
    }

    /// The server spawned it: a new character, whole and with empty hands. Its rounds stay, and
    /// the server gives its weapon and armour again.
    pub(super) fn spawned(&mut self) {
        self.health = FULL_HEALTH;
        (self.dead, self.died) = (false, None);
        self.armour = 0.0;
        (self.weapon, self.load) = (0, None);
    }

    /// An order about the body of player `me`, heard at `now`: what to tell the server, and what
    /// happened goes to `notes`.
    pub(super) fn heard(
        &mut self,
        order: &Order,
        me: Option<PlayerId>,
        now: Duration,
        notes: &mut Vec<String>,
    ) -> Vec<ToServer> {
        let mut said = Vec::new();
        match order {
            Order::Damage(damage) if me.is_some_and(|me| me.get() == damage.target) => {
                self.hurt(damage, now, notes);
            }
            Order::Armour(armour) => {
                self.armour = armour.amount as f32;
                notes.push(format!("armour is {}", armour.amount));
            }
            Order::GiveWeapon(given) => {
                self.weapon = given.weapon;
                self.learn(given.weapon, &mut said);
                if self.given.insert(given.weapon) && self.loaded() == 0 {
                    self.load = Some((given.weapon, now + LOAD_WAIT));
                }
                notes.push(format!("has weapon {:#010x} in hand", given.weapon));
            }
            Order::TakeWeapon(taken) => {
                self.given.remove(&taken.weapon);
                if self.weapon == taken.weapon {
                    (self.weapon, self.load) = (0, None);
                }
                notes.push(format!("weapon {:#010x} taken", taken.weapon));
            }
            Order::Ammo(ammo) => self.ammo(ammo, &mut said),
            Order::Condition(condition) => {
                self.frozen = condition.flags & player_flag::FROZEN != 0;
            }
            _ => {}
        }
        said
    }

    /// The server's word of its health and armour after a hit, or after a resource set them.
    fn hurt(&mut self, damage: &Damage, now: Duration, notes: &mut Vec<String>) {
        if let Some(armour) = damage.armour {
            self.armour = armour;
        }
        if damage.dead {
            (self.health, self.armour, self.dead) = (0, 0.0, true);
            self.died.get_or_insert(now);
            notes.push(match damage.attacker {
                0 => "died".to_owned(),
                attacker => format!("died, by {attacker}"),
            });
            return;
        }
        // Alive by the server's word: never a health that says otherwise.
        self.health = damage.health.round().clamp(1.0, f32::from(u16::MAX)) as u16;
        let by = match damage.attacker {
            0 => String::new(),
            attacker => format!(" (by {attacker})"),
        };
        notes.push(format!(
            "health is {}, armour {:.0}{by}",
            self.health, self.armour
        ));
    }

    /// Rounds the server gave or took.
    fn ammo(&mut self, ammo: &Ammo, said: &mut Vec<ToServer>) {
        if ammo.fresh {
            self.rounds.clear();
        }
        for (weapon, _) in &ammo.weapons {
            self.learn(*weapon, said);
        }
        for (kind, by) in ammo.weapons.iter().chain(&ammo.types) {
            let rounds = self.rounds.entry(*kind).or_default();
            *rounds = rounds.saturating_add_signed(*by);
            if self.load.is_some_and(|(weapon, _)| weapon == *kind) {
                self.load = None;
            }
        }
    }

    /// Tell the server what `weapon` takes, the first time.
    fn learn(&mut self, weapon: u32, said: &mut Vec<ToServer>) {
        if weapon != 0 && self.told.insert(weapon) {
            said.push(ToServer::AmmoType {
                weapon,
                ammo: weapon,
            });
        }
    }

    /// The first load of a weapon given without rounds, once it is due at `now`.
    pub(super) fn first_load(&mut self, now: Duration) -> Option<ToServer> {
        let (weapon, _) = self.load.take_if(|(_, due)| now >= *due)?;
        self.rounds.insert(weapon, FIRST_LOAD);
        Some(ToServer::AmmoGained {
            ammo: weapon,
            rounds: FIRST_LOAD,
        })
    }
}
