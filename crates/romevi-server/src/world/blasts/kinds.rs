// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's default explosion table: how much each explosion type hurts a player, and how
//! far.
//!
//! Damage is in points of a 100-point health bar (scaled to the victim's own maximum when
//! applied, as the weapon table's): the full amount within `inner` metres of the centre, falling
//! in a straight line to the edge's at `radius`, and nothing past it. Cover counts: a player
//! behind an occluder box (or, with a baked map, a wall of it) is not hurt, on doubt they are
//! (`crate::world::sight`, decision 12 of `docs/design/SERVER-AUTHORITY.md`).
//!
//! The types are the game's own, by its numbers, with the radius and damage of its explosion
//! definitions ([`super::table`]; what is ours in it is said by the script that makes it). A
//! number the game has no type for does [`UNKNOWN`]'s damage. Resources change any type with
//! `SetExplosionDamage`.
use super::table::TABLE;

/// What one explosion type does to players.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kind {
    /// Points of a 100-point bar at the centre.
    pub damage: f32,
    /// Points at the edge, `radius` from the centre: nothing past it.
    pub edge: f32,
    /// Metres within which the full damage is done.
    pub inner: f32,
    /// Metres at which it ends.
    pub radius: f32,
    /// It leaves a fire where it went off (each game lights its own; the server keeps it for the
    /// fire's damage).
    pub burns: bool,
}

/// The narrowest a blast's radius or fall-off is taken as, in metres: never a division by zero.
const MIN_SPAN: f32 = 0.01;

/// The share of its radius within which a type a resource gave a damage does all of it.
const SET_INNER_SHARE: f32 = 0.25;

pub(super) const fn kind(damage: f32, edge: f32, inner: f32, radius: f32, burns: bool) -> Kind {
    Kind {
        damage,
        edge,
        inner,
        radius,
        burns,
    }
}

/// What a number the game has no type for does.
pub(crate) const UNKNOWN: Kind = kind(50.0, 0.0, 2.0, 8.0, false);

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
        let points = self.edge + (self.damage - self.edge) * share.clamp(0.0, 1.0);
        (points * scale.max(0.0)).max(0.0)
    }

    /// This type with a resource's damage and radius in place of the table's: all of it within
    /// [`SET_INNER_SHARE`] of the radius, falling to nothing at the radius.
    pub(crate) fn with(self, damage: f32, radius: Option<f32>) -> Kind {
        let radius = radius.unwrap_or(self.radius).max(MIN_SPAN);
        Kind {
            damage,
            edge: 0.0,
            inner: radius * SET_INNER_SHARE,
            radius,
            burns: self.burns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's numbers for the types tested here.
    const GRENADE: u32 = 0;
    const MOLOTOV: u32 = 2;
    const CAR: u32 = 5;
    const WATER_HYDRANT: u32 = 10;
    const BZ_GAS: u32 = 14;
    const ROCKET: u32 = 38;

    fn close(points: f32, expected: f32) -> bool {
        (points - expected).abs() < 0.1
    }

    #[test]
    fn damage_falls_from_the_centre_to_the_edge_s_and_is_nothing_past_it() {
        let grenade = of(GRENADE);
        assert_eq!(grenade.points(0.0, 1.0), 100.0);
        assert!(close(grenade.points(3.0, 1.0), 68.75));
        assert!(close(grenade.points(5.999, 1.0), 37.5));
        assert_eq!(grenade.points(6.0, 1.0), 0.0);
        assert_eq!(grenade.points(50.0, 1.0), 0.0);
        assert!(close(grenade.points(3.0, 0.5), 34.375));
        assert_eq!(grenade.points(f32::NAN, 1.0), 0.0);
        assert_eq!(grenade.points(1.0, -1.0), 0.0);
        // A rocket's whole bar reaches some way.
        let rocket = of(ROCKET);
        assert_eq!(rocket.points(4.5, 1.0), 100.0);
        assert!(close(rocket.points(6.99, 1.0), 25.3));
    }

    #[test]
    fn the_types_go_by_the_game_s_numbers() {
        assert!(of(MOLOTOV).burns && of(CAR).burns && !of(ROCKET).burns);
        assert_eq!(of(MOLOTOV).damage, 15.0);
        assert_eq!((of(CAR).damage, of(CAR).radius), (100.0, 7.0));
        assert_eq!(of(WATER_HYDRANT).points(0.0, 1.0), 0.0);
        assert_eq!(of(BZ_GAS).points(0.0, 1.0), 5.0);
        assert_eq!(of(9999), UNKNOWN);
    }

    #[test]
    fn no_type_does_more_than_a_whole_bar_or_grows_with_distance() {
        for (number, kind) in TABLE.iter().enumerate() {
            assert!((0.0..=100.0).contains(&kind.damage), "{number}");
            assert!((0.0..=kind.damage).contains(&kind.edge), "{number}");
            assert!(kind.inner <= kind.radius, "{number}");
        }
    }

    #[test]
    fn a_resource_s_damage_falls_to_nothing_at_its_radius() {
        let rocket = of(ROCKET);
        let wider = rocket.with(60.0, Some(20.0));
        assert_eq!((wider.damage, wider.inner, wider.radius), (60.0, 5.0, 20.0));
        assert_eq!(wider.points(5.0, 1.0), 60.0);
        assert_eq!(wider.points(12.5, 1.0), 30.0);
        assert_eq!(rocket.with(60.0, None).radius, 7.0);
    }
}
