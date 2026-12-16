// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources set for explosions, projectiles and fire.
use std::collections::BTreeMap;

use romevi_script::Blast;

use super::{Kind, finite, kinds};

/// The most damage a resource may give a blast type.
const MAX_DAMAGE: f32 = 1000.0;
/// The widest radius a resource may give a blast type, in metres.
const MAX_RADIUS: f32 = 100.0;

/// A zone where no explosion, launch or fire is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub center: [f32; 3],
    /// Metres, measured on the ground.
    pub radius: f32,
}

/// What a blast rule is about, for its owner.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owned {
    /// Every explosion type's setting.
    Explosions,
    Explosion(u32),
    Damage(u32),
    /// Every projectile's setting.
    Projectiles,
    Projectile(u32),
    Fire,
    Zone(String),
}

/// What resources set for explosions, projectiles and fire.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rules {
    /// Every explosion type, unless [`Rules::explosions`] says otherwise for one.
    pub explosions_allowed: bool,
    pub explosions: BTreeMap<u32, bool>,
    /// A type's damage and radius in place of the table's.
    pub damage: BTreeMap<u32, (f32, Option<f32>)>,
    pub projectiles_allowed: bool,
    pub projectiles: BTreeMap<u32, bool>,
    pub fire_allowed: bool,
    pub zones: BTreeMap<String, Zone>,
    /// The resource that set each; its rules go when it stops.
    owners: crate::world::fights::Owners<Owned>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            explosions_allowed: true,
            explosions: BTreeMap::new(),
            damage: BTreeMap::new(),
            projectiles_allowed: true,
            projectiles: BTreeMap::new(),
            fire_allowed: true,
            zones: BTreeMap::new(),
            owners: crate::world::fights::Owners::default(),
        }
    }
}

impl Rules {
    /// Take resource `owner`'s rule. Orders ([`Blast::Explode`], [`Blast::Ignite`]) are not
    /// rules and change nothing here.
    pub(crate) fn change(&mut self, owner: &str, blast: &Blast) {
        match blast {
            Blast::ExplosionAllowed { kind, allowed } => match kind {
                Some(kind) => {
                    self.explosions.insert(*kind, *allowed);
                    self.owners.mark(Owned::Explosion(*kind), owner, true);
                }
                None => {
                    self.explosions.clear();
                    self.owners
                        .retain(|key| !matches!(key, Owned::Explosion(_)));
                    self.explosions_allowed = *allowed;
                    self.owners.mark(Owned::Explosions, owner, !*allowed);
                }
            },
            Blast::ExplosionDamage {
                kind,
                damage,
                radius,
            } => match damage {
                Some(damage) if damage.is_finite() => {
                    let radius = radius.filter(|r| r.is_finite() && *r > 0.0);
                    self.damage.insert(
                        *kind,
                        (
                            damage.clamp(0.0, MAX_DAMAGE),
                            radius.map(|radius| radius.min(MAX_RADIUS)),
                        ),
                    );
                    self.owners.mark(Owned::Damage(*kind), owner, true);
                }
                _ => {
                    self.damage.remove(kind);
                    self.owners.mark(Owned::Damage(*kind), owner, false);
                }
            },
            Blast::ProjectileAllowed { weapon, allowed } => match weapon {
                Some(weapon) => {
                    self.projectiles.insert(*weapon, *allowed);
                    self.owners.mark(Owned::Projectile(*weapon), owner, true);
                }
                None => {
                    self.projectiles.clear();
                    self.owners
                        .retain(|key| !matches!(key, Owned::Projectile(_)));
                    self.projectiles_allowed = *allowed;
                    self.owners.mark(Owned::Projectiles, owner, !*allowed);
                }
            },
            Blast::FireAllowed { allowed } => {
                self.fire_allowed = *allowed;
                self.owners.mark(Owned::Fire, owner, !*allowed);
            }
            Blast::Zone {
                name,
                center,
                radius,
            } => match radius {
                Some(radius) if radius.is_finite() && *radius > 0.0 && finite(*center) => {
                    self.zones.insert(
                        name.clone(),
                        Zone {
                            center: *center,
                            radius: *radius,
                        },
                    );
                    self.owners.mark(Owned::Zone(name.clone()), owner, true);
                }
                _ => {
                    self.zones.remove(name);
                    self.owners.mark(Owned::Zone(name.clone()), owner, false);
                }
            },
            Blast::Explode { .. } | Blast::Ignite { .. } => {}
        }
    }

    /// Resource `owner` stopped: the rules it set go back to the defaults.
    pub(crate) fn stopped(&mut self, owner: &str) {
        for key in self.owners.take(owner) {
            match key {
                Owned::Explosions => self.explosions_allowed = true,
                Owned::Explosion(kind) => {
                    self.explosions.remove(&kind);
                }
                Owned::Damage(kind) => {
                    self.damage.remove(&kind);
                }
                Owned::Projectiles => self.projectiles_allowed = true,
                Owned::Projectile(weapon) => {
                    self.projectiles.remove(&weapon);
                }
                Owned::Fire => self.fire_allowed = true,
                Owned::Zone(name) => {
                    self.zones.remove(&name);
                }
            }
        }
    }

    pub(crate) fn explosion_allowed(&self, kind: u32) -> bool {
        self.explosions
            .get(&kind)
            .copied()
            .unwrap_or(self.explosions_allowed)
    }

    pub(crate) fn projectile_allowed(&self, weapon: u32) -> bool {
        self.projectiles
            .get(&weapon)
            .copied()
            .unwrap_or(self.projectiles_allowed)
    }

    /// Inside a zone where nothing of this is taken.
    pub(crate) fn forbidden_at(&self, at: [f32; 3]) -> bool {
        self.zones
            .values()
            .any(|zone| (at[0] - zone.center[0]).hypot(at[1] - zone.center[1]) <= zone.radius)
    }

    /// What an explosion type does, with the resources' damage.
    pub(crate) fn kind(&self, kind: u32) -> Kind {
        let table = kinds::of(kind);
        match self.damage.get(&kind) {
            Some((damage, radius)) => table.with(*damage, *radius),
            None => table,
        }
    }
}
