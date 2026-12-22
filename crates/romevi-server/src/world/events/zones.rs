// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where no street event of the game starts: spheres by name.
use std::collections::BTreeMap;

use crate::config::{EventZone, MAX_EVENT_ZONES};

/// The zones the owner set, by name.
#[derive(Debug, Default)]
pub(crate) struct Zones(BTreeMap<String, EventZone>);

/// What adding a zone did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Added {
    New,
    /// It took the place of the zone of its name.
    Moved,
    /// There are [`MAX_EVENT_ZONES`] already.
    Full,
}

impl Zones {
    /// Keep `zone`, in the place of the one of its name.
    pub(crate) fn add(&mut self, zone: EventZone) -> Added {
        if let Some(known) = self.0.get_mut(&zone.name) {
            *known = zone;
            return Added::Moved;
        }
        if self.0.len() >= MAX_EVENT_ZONES {
            return Added::Full;
        }
        self.0.insert(zone.name.clone(), zone);
        Added::New
    }

    /// Whether `at` is in a zone; on its edge counts as inside.
    pub(crate) fn hold(&self, at: [f32; 3]) -> bool {
        self.0
            .values()
            .any(|zone| super::accept::distance(zone.centre, at) <= zone.radius)
    }

    /// Forget the zone `name`; whether there was one.
    pub(crate) fn remove(&mut self, name: &str) -> bool {
        self.0.remove(name).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str, x: f32) -> EventZone {
        EventZone {
            name: name.into(),
            centre: [x, 0.0, 0.0],
            radius: 100.0,
        }
    }

    #[test]
    fn a_zone_is_added_moved_and_removed_by_name() {
        let mut zones = Zones::default();
        assert_eq!(zones.add(zone("spawn", 0.0)), Added::New);
        assert_eq!(zones.add(zone("spawn", 500.0)), Added::Moved);
        assert_eq!(zones.0["spawn"].centre[0], 500.0);
        assert!(zones.remove("spawn") && !zones.remove("spawn"));
    }

    #[test]
    fn a_place_is_held_up_to_a_zone_s_edge() {
        let mut zones = Zones::default();
        assert!(!zones.hold([0.0; 3]));
        zones.add(zone("spawn", 0.0));
        assert!(zones.hold([100.0, 0.0, 0.0]), "on the edge");
        assert!(!zones.hold([100.1, 0.0, 0.0]));
        assert!(!zones.hold([80.0, 80.0, 0.0]));
        assert!(!zones.hold([0.0, 0.0, 101.0]), "a sphere: height counts");
    }

    #[test]
    fn a_full_list_takes_no_new_zone_but_still_moves_one() {
        let mut zones = Zones::default();
        for number in 0..MAX_EVENT_ZONES {
            assert_eq!(zones.add(zone(&format!("zone{number}"), 0.0)), Added::New);
        }
        assert_eq!(zones.add(zone("more", 0.0)), Added::Full);
        assert_eq!(zones.add(zone("zone1", 9.0)), Added::Moved);
    }
}
