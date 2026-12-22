// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives a resource may ask only about the player's own person in that game.
//!
//! On this game build a few natives fault inside the game when the person they are given is
//! anyone but the player's own (another player's stand-in, a person of the street): an access
//! violation inside the native, and a fault there can leave the game's native lock held, so
//! the game stands soon after. The game refuses such a call before it is laid out; only the
//! game knows which person is its own.

use serde_json::Value;

use super::kinds::Native;

/// The natives a resource may give only the player's own person, as their first argument.
pub const OWN_PED_ONLY: &[&str] = &[
    "GET_VEHICLE_PED_IS_ENTERING",
    "IS_PED_GETTING_INTO_A_VEHICLE",
];

/// Why, in words for the script's author and the reference.
const WHY: &str = "the game faults when asked about anyone else";

impl Native {
    /// Whether a resource may give this native only the player's own person.
    pub fn own_ped_only(&self) -> bool {
        OWN_PED_ONLY.contains(&self.name)
    }

    /// The rule in a sentence, for the reference; none for other natives.
    pub fn own_ped_note(&self) -> Option<String> {
        self.own_ped_only()
            .then(|| format!("A resource may give it only the player's own person: {WHY}."))
    }
}

/// Whether a resource's `args` for `native` keep to the rule: the person given is `own` (the
/// player's own person in this game as natives answer it, if it has one). An argument that is
/// not an entity is left to the argument checks.
pub fn check_own_ped(native: &Native, args: &[Value], own: Option<&Value>) -> Result<(), String> {
    if !native.own_ped_only() {
        return Ok(());
    }
    let Some(given) = args.first().and_then(super::prepare::guid) else {
        return Ok(());
    };
    if own.and_then(super::prepare::guid) == Some(given) {
        return Ok(());
    }
    Err(format!(
        "{}: argument 1 is not this player's own person, and only theirs may be given: {WHY}",
        native.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table;
    use serde_json::json;

    /// The player's own person, as natives take it.
    const OWN: u128 = 0x0000_0001_0000_0002_0000_0003_0000_0004;
    /// Somebody else.
    const OTHER: u128 = 0x0000_0005_0000_0006_0000_0007_0000_0008;

    fn entity(guid: u128) -> Value {
        json!(format!("{guid:032X}"))
    }

    fn native(name: &str) -> &'static Native {
        table().find(name).unwrap()
    }

    #[test]
    fn every_name_is_a_native_of_the_table_that_takes_a_person_first() {
        for name in OWN_PED_ONLY {
            let native = native(name);
            assert!(native.own_ped_only());
            assert_eq!(native.parameters[0].written, "Ped", "{name}");
        }
    }

    #[test]
    fn only_the_players_own_person_is_let_through() {
        for name in OWN_PED_ONLY {
            let native = native(name);
            assert!(check_own_ped(native, &[entity(OWN)], Some(&entity(OWN))).is_ok());
            let refused = check_own_ped(native, &[entity(OTHER)], Some(&entity(OWN))).unwrap_err();
            assert!(
                refused.contains(name) && refused.contains("own person"),
                "{refused}"
            );
            assert!(
                check_own_ped(native, &[entity(OWN)], None).is_err(),
                "no person of its own"
            );
        }
    }

    #[test]
    fn other_natives_and_arguments_that_are_no_entity_are_not_judged_here() {
        let other = native("IS_PED_IN_ANY_VEHICLE");
        assert!(check_own_ped(other, &[entity(OTHER)], Some(&entity(OWN))).is_ok());
        assert!(other.own_ped_note().is_none());
        let entering = native(OWN_PED_ONLY[0]);
        assert!(check_own_ped(entering, &[json!("not an entity")], Some(&entity(OWN))).is_ok());
        assert!(entering.own_ped_note().unwrap().contains("own person"));
    }
}
