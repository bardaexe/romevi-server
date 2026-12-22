// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's default explosion table: how much each explosion type hurts a player, and how
//! far.
//!
//! Damage is in points of a 100-point health bar (scaled to the victim's own maximum when
//! applied, as the weapon table's): the full amount within `inner` metres of the centre, falling
//! in a straight line to nothing at `radius`. Cover counts: a player behind an occluder box (or,
//! with a baked map, a wall of it) is not hurt, on doubt they are (`crate::world::sight`,
//! decision 12 of `docs/design/SERVER-AUTHORITY.md`).
//!
//! The types are numbered as the script natives' `explosionType` was in the previous game of the
//! series (0 a grenade, 4 a rocket, 7 a car...). This build's `ExplosionType` list has not been
//! read yet: until it is, a type is taken by that numbering, and a type the table does not know
//! does [`UNKNOWN`]'s damage. Resources change any type with `SetExplosionDamage`.

/// What one explosion type does to players.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kind {
    /// Points of a 100-point bar at the centre.
    pub damage: f32,
    /// Metres within which the full damage is done.
    pub inner: f32,
    /// Metres at which it falls to nothing.
    pub radius: f32,
    /// It leaves a fire where it went off (each game lights its own; the server keeps it for the
    /// fire's damage).
    pub burns: bool,
}

/// The narrowest a blast's radius or fall-off is taken as, in metres: never a division by zero.
const MIN_SPAN: f32 = 0.01;

const fn kind(damage: f32, inner: f32, radius: f32, burns: bool) -> Kind {
    Kind {
        damage,
        inner,
        radius,
        burns,
    }
}

/// What a type the table does not know does.
pub(crate) const UNKNOWN: Kind = kind(50.0, 2.0, 8.0, false);

/// By type number.
const TABLE: [Kind; 36] = [
    kind(100.0, 2.0, 8.0, false),  // 0 grenade
    kind(100.0, 2.0, 8.0, false),  // 1 grenade launcher
    kind(100.0, 3.0, 10.0, false), // 2 sticky bomb
    kind(15.0, 1.0, 4.0, true),    // 3 molotov
    kind(100.0, 3.0, 10.0, false), // 4 rocket
    kind(100.0, 4.0, 14.0, false), // 5 tank shell
    kind(100.0, 3.0, 10.0, true),  // 6 high octane
    kind(80.0, 2.5, 9.0, true),    // 7 car
    kind(100.0, 5.0, 18.0, true),  // 8 plane
    kind(100.0, 4.0, 14.0, true),  // 9 petrol pump
    kind(70.0, 2.0, 7.0, true),    // 10 bike
    kind(5.0, 0.5, 3.0, false),    // 11 steam
    kind(20.0, 0.5, 4.0, true),    // 12 flame
    kind(0.0, 0.0, 1.0, false),    // 13 water hydrant
    kind(30.0, 1.0, 4.0, true),    // 14 gas canister, directed
    kind(90.0, 3.0, 10.0, true),   // 15 boat
    kind(100.0, 6.0, 20.0, true),  // 16 ship
    kind(100.0, 3.0, 12.0, true),  // 17 truck
    kind(30.0, 0.5, 2.5, false),   // 18 explosive bullet
    kind(0.0, 0.0, 1.0, false),    // 19 smoke grenade launcher
    kind(0.0, 0.0, 1.0, false),    // 20 smoke grenade
    kind(5.0, 2.0, 6.0, false),    // 21 tear gas
    kind(0.0, 0.0, 1.0, false),    // 22 flare
    kind(70.0, 2.0, 8.0, true),    // 23 gas canister
    kind(0.0, 0.0, 1.0, false),    // 24 extinguisher
    kind(100.0, 3.0, 10.0, false), // 25 programmable charge
    kind(100.0, 4.0, 14.0, true),  // 26 train
    kind(80.0, 2.5, 9.0, true),    // 27 barrel
    kind(80.0, 2.5, 9.0, true),    // 28 propane
    kind(100.0, 5.0, 18.0, true),  // 29 blimp
    kind(40.0, 1.0, 5.0, true),    // 30 flame burst
    kind(100.0, 5.0, 18.0, true),  // 31 tanker
    kind(100.0, 3.0, 10.0, false), // 32 aircraft rocket
    kind(40.0, 0.5, 3.0, false),   // 33 vehicle cannon round
    kind(80.0, 2.5, 9.0, true),    // 34 fuel tank
    kind(0.0, 0.0, 1.0, false),    // 35 bird droppings
];

/// The table's entry for an explosion type.
pub(crate) fn of(kind: u32) -> Kind {
    TABLE.get(kind as usize).copied().unwrap_or(UNKNOWN)
}

impl Kind {
    /// The points this explosion takes from a player `distance` metres from its centre, at
    /// `scale`.
    pub(crate) fn points(self, distance: f32, scale: f32) -> f32 {
        if !distance.is_finite() || !scale.is_finite() || distance >= self.radius {
            return 0.0;
        }
        let share = if distance <= self.inner {
            1.0
        } else {
            (self.radius - distance) / (self.radius - self.inner).max(MIN_SPAN)
        };
        (self.damage * share.clamp(0.0, 1.0) * scale.max(0.0)).max(0.0)
    }

    /// This type with a resource's damage and radius in place of the table's; the inner part
    /// keeps its share of the radius.
    pub(crate) fn with(self, damage: f32, radius: Option<f32>) -> Kind {
        let radius_now = radius.unwrap_or(self.radius).max(MIN_SPAN);
        let share = if self.radius > 0.0 {
            self.inner / self.radius
        } else {
            0.0
        };
        Kind {
            damage,
            inner: radius_now * share,
            radius: radius_now,
            burns: self.burns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_falls_from_the_centre_to_nothing_at_the_radius() {
        let rocket = of(4);
        assert_eq!(rocket.points(0.0, 1.0), 100.0);
        assert_eq!(rocket.points(3.0, 1.0), 100.0);
        assert_eq!(rocket.points(6.5, 1.0), 50.0);
        assert_eq!(rocket.points(10.0, 1.0), 0.0);
        assert_eq!(rocket.points(50.0, 1.0), 0.0);
        assert_eq!(rocket.points(6.5, 0.5), 25.0);
        assert_eq!(rocket.points(f32::NAN, 1.0), 0.0);
        assert_eq!(rocket.points(1.0, -1.0), 0.0);
        assert_eq!(of(9999), UNKNOWN);
        assert!(of(3).burns && !of(4).burns);
        // A resource's radius keeps the inner part's share.
        let wider = rocket.with(60.0, Some(20.0));
        assert_eq!((wider.damage, wider.inner, wider.radius), (60.0, 6.0, 20.0));
        assert_eq!(rocket.with(60.0, None).radius, 10.0);
        // Harmless types are harmless at any distance.
        for harmless in [13, 19, 20, 22, 24, 35] {
            assert_eq!(of(harmless).points(0.0, 1.0), 0.0);
        }
    }
}
