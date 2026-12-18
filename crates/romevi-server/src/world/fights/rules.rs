// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources set for fights: weapon damage, teams and friendly fire, safe zones.
use super::weapons;
use romevi_session::PlayerId;
use std::collections::BTreeMap;

/// The most damage a resource may give a weapon.
const MAX_WEAPON_DAMAGE: f32 = 1000.0;

/// A safe zone: no one inside it is hurt by a player, and no one inside it hurts a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub center: [f32; 3],
    /// Metres, measured on the ground (height does not count).
    pub radius: f32,
}

/// Who set each of a set of rules (by `K`, what the rule is about): a resource's rules go when
/// it stops. A rule set back to the default has no owner; a rule another resource changes is
/// that one's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owners<K>(BTreeMap<K, String>);

impl<K> Default for Owners<K> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: Ord + Clone> Owners<K> {
    /// `owner` set the rule about `key`, or (`set` false) put it back to the default.
    pub(crate) fn mark(&mut self, key: K, owner: &str, set: bool) {
        if set {
            self.0.insert(key, owner.to_owned());
        } else {
            self.0.remove(&key);
        }
    }

    /// Forget the owners of the rules `keep` refuses.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.0.retain(|key, _| keep(key));
    }

    /// The rules `owner` set, forgotten.
    pub(crate) fn take(&mut self, owner: &str) -> Vec<K> {
        let keys: Vec<K> = self
            .0
            .iter()
            .filter(|(_, by)| *by == owner)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &keys {
            self.0.remove(key);
        }
        keys
    }
}

/// What a fight rule is about, for its owner.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owned {
    Damage(u32),
    FriendlyFire,
    Team(PlayerId),
    Zone(String),
    Variant(PlayerId),
}

/// What resources set for fights.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rules {
    /// Damage of a weapon in points of a 100-point bar, in place of the table's.
    pub damage: BTreeMap<u32, f32>,
    /// Whether players on the same team hurt each other.
    pub friendly_fire: bool,
    pub teams: BTreeMap<PlayerId, String>,
    pub zones: BTreeMap<String, Zone>,
    /// The weapon each player holds as one a resource defined (`Weapon.Define`), and its values.
    pub variants: BTreeMap<PlayerId, (u32, romevi_script::WeaponVariant)>,
    /// The resource that set each.
    owners: Owners<Owned>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            damage: BTreeMap::new(),
            friendly_fire: true,
            teams: BTreeMap::new(),
            zones: BTreeMap::new(),
            variants: BTreeMap::new(),
            owners: Owners::default(),
        }
    }
}

/// A rule change from a resource (`romevi_script::FightRule`).
impl Rules {
    /// Take `owner`'s rule.
    pub(crate) fn change(&mut self, owner: &str, rule: romevi_script::FightRule) {
        use romevi_script::FightRule;
        match rule {
            FightRule::WeaponDamage { weapon, damage } => match damage {
                Some(damage) if damage.is_finite() => {
                    self.damage
                        .insert(weapon, damage.clamp(0.0, MAX_WEAPON_DAMAGE));
                    self.owners.mark(Owned::Damage(weapon), owner, true);
                }
                _ => {
                    self.damage.remove(&weapon);
                    self.owners.mark(Owned::Damage(weapon), owner, false);
                }
            },
            FightRule::FriendlyFire { enabled } => {
                self.friendly_fire = enabled;
                self.owners.mark(Owned::FriendlyFire, owner, !enabled);
            }
            FightRule::Team { player, team } => {
                let player = PlayerId::new(player);
                self.owners.mark(Owned::Team(player), owner, team.is_some());
                match team {
                    Some(team) => {
                        self.teams.insert(player, team);
                    }
                    None => {
                        self.teams.remove(&player);
                    }
                }
            }
            FightRule::SafeZone {
                name,
                center,
                radius,
            } => match radius {
                Some(radius)
                    if radius.is_finite()
                        && radius > 0.0
                        && center.iter().all(|c| c.is_finite()) =>
                {
                    self.owners.mark(Owned::Zone(name.clone()), owner, true);
                    self.zones.insert(name, Zone { center, radius });
                }
                _ => {
                    self.owners.mark(Owned::Zone(name.clone()), owner, false);
                    self.zones.remove(&name);
                }
            },
            FightRule::Variant {
                player,
                weapon,
                variant,
            } => self.hold(owner, PlayerId::new(player), weapon, variant),
        }
    }

    /// Player `player` holds `weapon` as `variant` (none: the game's own weapon).
    fn hold(
        &mut self,
        owner: &str,
        player: PlayerId,
        weapon: u32,
        variant: Option<romevi_script::WeaponVariant>,
    ) {
        let usable = variant.filter(|variant| {
            variant.damage.is_none_or(f32::is_finite)
                && variant
                    .range
                    .is_none_or(|range| range.is_finite() && range > 0.0)
                && variant.headshot.is_finite()
        });
        self.owners
            .mark(Owned::Variant(player), owner, usable.is_some());
        match usable {
            Some(variant) => {
                self.variants.insert(player, (weapon, variant));
            }
            None => {
                self.variants.remove(&player);
            }
        }
    }

    /// The defined weapon `player` fires when they fire `weapon`, if they hold one.
    pub(crate) fn variant(
        &self,
        player: PlayerId,
        weapon: u32,
    ) -> Option<&romevi_script::WeaponVariant> {
        self.variants
            .get(&player)
            .filter(|(held, _)| *held == weapon)
            .map(|(_, variant)| variant)
    }

    /// Resource `owner` stopped: the rules it set go back to the defaults.
    pub(crate) fn stopped(&mut self, owner: &str) {
        for key in self.owners.take(owner) {
            match key {
                Owned::Damage(weapon) => {
                    self.damage.remove(&weapon);
                }
                Owned::FriendlyFire => self.friendly_fire = true,
                Owned::Team(player) => {
                    self.teams.remove(&player);
                }
                Owned::Zone(name) => {
                    self.zones.remove(&name);
                }
                Owned::Variant(player) => {
                    self.variants.remove(&player);
                }
            }
        }
    }

    /// The points a hit with `weapon` takes.
    pub(crate) fn damage(&self, weapon: u32) -> f32 {
        self.damage
            .get(&weapon)
            .copied()
            .unwrap_or_else(|| weapons::class(weapon).damage())
    }

    pub(crate) fn safe(&self, at: [f32; 3]) -> bool {
        self.zones
            .values()
            .any(|zone| (at[0] - zone.center[0]).hypot(at[1] - zone.center[1]) <= zone.radius)
    }

    pub(crate) fn teammates(&self, a: PlayerId, b: PlayerId) -> bool {
        self.teams
            .get(&a)
            .is_some_and(|team| self.teams.get(&b) == Some(team))
    }
}
