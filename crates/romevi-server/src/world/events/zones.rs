// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where no street event of the game starts: spheres by name, the owner's and
//! each resource's own.
use std::collections::BTreeMap;

use crate::config::{EventZone, MAX_EVENT_ZONES};

/// Whose the owner's zones are, beside the resources' by their names: no resource has it.
pub(crate) const OWNER: &str = "";

/// The zones, by whose they are and their name.
#[derive(Debug, Default)]
pub(crate) struct Zones(BTreeMap<(String, String), EventZone>);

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
    /// Keep `whose` `zone`, in the place of their one of its name.
    pub(crate) fn add(&mut self, whose: &str, zone: EventZone) -> Added {
        let key = (whose.to_owned(), zone.name.clone());
        if let Some(known) = self.0.get_mut(&key) {
            *known = zone;
            return Added::Moved;
        }
        if self.0.len() >= MAX_EVENT_ZONES {
            return Added::Full;
        }
        self.0.insert(key, zone);
        Added::New
    }

    /// Whether `at` is in a zone; on its edge counts as inside.
    pub(crate) fn hold(&self, at: [f32; 3]) -> bool {
        self.0
            .values()
            .any(|zone| super::accept::distance(zone.centre, at) <= zone.radius)
    }

    /// Forget `whose` zone `name`; whether there was one.
    pub(crate) fn remove(&mut self, whose: &str, name: &str) -> bool {
        self.0
            .remove(&(whose.to_owned(), name.to_owned()))
            .is_some()
    }

    /// `resource` stopped: its zones go.
    pub(crate) fn stopped(&mut self, resource: &str) {
        self.0.retain(|(whose, _), _| whose != resource);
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
        assert_eq!(zones.add(OWNER, zone("spawn", 0.0)), Added::New);
        assert_eq!(zones.add(OWNER, zone("spawn", 500.0)), Added::Moved);
        assert_eq!(
            zones.0[&(String::new(), "spawn".to_owned())].centre[0],
            500.0
        );
        assert!(zones.remove(OWNER, "spawn") && !zones.remove(OWNER, "spawn"));
    }

    #[test]
    fn a_place_is_held_up_to_a_zone_s_edge() {
        let mut zones = Zones::default();
        assert!(!zones.hold([0.0; 3]));
        zones.add(OWNER, zone("spawn", 0.0));
        assert!(zones.hold([100.0, 0.0, 0.0]), "on the edge");
        assert!(!zones.hold([100.1, 0.0, 0.0]));
        assert!(!zones.hold([80.0, 80.0, 0.0]));
        assert!(!zones.hold([0.0, 0.0, 101.0]), "a sphere: height counts");
    }

    #[test]
    fn a_resource_s_zones_are_its_own_and_go_with_it() {
        let mut zones = Zones::default();
        zones.add(OWNER, zone("spawn", 0.0));
        assert_eq!(zones.add("arena", zone("spawn", 5000.0)), Added::New);
        assert!(!zones.remove("arena", "market") && !zones.remove("other", "spawn"));
        zones.stopped("arena");
        assert!(zones.hold([0.0; 3]) && !zones.hold([5000.0, 0.0, 0.0]));
    }

    #[test]
    fn a_full_list_takes_no_new_zone_but_still_moves_one() {
        let mut zones = Zones::default();
        for number in 0..MAX_EVENT_ZONES {
            assert_eq!(
                zones.add(OWNER, zone(&format!("zone{number}"), 0.0)),
                Added::New
            );
        }
        assert_eq!(zones.add(OWNER, zone("more", 0.0)), Added::Full);
        assert_eq!(zones.add(OWNER, zone("zone1", 9.0)), Added::Moved);
    }
}
