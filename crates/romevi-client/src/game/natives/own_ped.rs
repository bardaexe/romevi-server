// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources' natives changed of the player's own person and did not put back, so the
//! framework gives it back when the resource stops or the session ends: a player must not stay
//! invisible, frozen, invincible, without collision, see-through or unhurtable after the resource
//! that did it is gone.
//!
//! A successful call on the player's own person is noted here ([`note`]): a change kept, a
//! putting back forgotten. [`taken_back`] hands over what a stopped resource left, but only what
//! no other resource still holds; [`back`] is the call that gives one back, the same a switch to
//! another server makes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use romevi_game::image::Image;
use serde_json::{Value, json};

use super::named::{NamedNative, native};

/// What of the player's own person a resource's native changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Setting {
    /// `SET_ENTITY_VISIBLE` off.
    Hidden,
    /// `FREEZE_ENTITY_POSITION` on.
    Frozen,
    /// `SET_ENTITY_INVINCIBLE` on.
    Invincible,
    /// `SET_ENTITY_COLLISION` with either of its switches off.
    NoCollision,
    /// `SET_ENTITY_ALPHA` below opaque.
    SeeThrough,
    /// `SET_ENTITY_CAN_BE_DAMAGED` off.
    Unhurtable,
    /// `SET_ENTITY_PROOFS` with any proof.
    Proofs,
}

/// An entity's alpha when it is opaque.
const OPAQUE: i64 = 255;
/// No proofs: `SET_ENTITY_PROOFS`'s bitset with none set.
const NO_PROOFS: i64 = 0;

/// The changes not put back, by resource.
static CHANGED: Mutex<BTreeMap<String, BTreeSet<Setting>>> = Mutex::new(BTreeMap::new());

/// What a call of `native` with `wire` (its arguments in the wire's form) does to the person it
/// is given: the setting, and whether it changes it (`true`) or puts it back (`false`). `None`
/// for any other native, and for arguments that cannot be read.
pub(crate) fn change(native: &romevi_natives::Native, wire: &[Value]) -> Option<(Setting, bool)> {
    let truth = |index: usize| {
        let value = wire.get(index)?;
        value
            .as_bool()
            .or_else(|| value.as_i64().map(|number| number != 0))
    };
    let number = |index: usize| wire.get(index)?.as_i64();
    Some(match native.name {
        "SET_ENTITY_VISIBLE" => (Setting::Hidden, !truth(1)?),
        "FREEZE_ENTITY_POSITION" => (Setting::Frozen, truth(1)?),
        "SET_ENTITY_INVINCIBLE" => (Setting::Invincible, truth(1)?),
        "SET_ENTITY_COLLISION" => (Setting::NoCollision, !(truth(1)? && truth(2)?)),
        "SET_ENTITY_ALPHA" => (Setting::SeeThrough, number(1)? < OPAQUE),
        "RESET_ENTITY_ALPHA" => (Setting::SeeThrough, false),
        "SET_ENTITY_CAN_BE_DAMAGED" => (Setting::Unhurtable, !truth(1)?),
        "SET_ENTITY_PROOFS" => (Setting::Proofs, number(1)? != NO_PROOFS),
        _ => return None,
    })
}

/// `resource` ran `native` with `args`, and the game took it: when it changed something of the
/// player's own person, that is kept; when it put it back, forgotten.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn note(
    image: &Image,
    resource: &str,
    native: &romevi_natives::Native,
    args: &[Value],
) {
    let Some(wire) = romevi_natives::prepare(native, args).ok() else {
        return;
    };
    let Some((setting, changed)) = change(native, &wire) else {
        return;
    };
    // SAFETY: the caller's promise.
    let own = unsafe { super::run(image, native!("PLAYER_PED_ID"), &[]) }.ok();
    if romevi_natives::is_own_ped(args, own.as_ref().and_then(|results| results.first())) {
        keep(resource, setting, changed);
    }
}

/// `resource` changed `setting` of the player's own person (`changed`), or put it back.
fn keep(resource: &str, setting: Setting, changed: bool) {
    let mut book = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    if changed {
        book.entry(resource.to_owned()).or_default().insert(setting);
    } else if let Some(kept) = book.get_mut(resource) {
        kept.remove(&setting);
        if kept.is_empty() {
            book.remove(resource);
        }
    }
}

/// What `resource` (every resource, for none) left changed, forgotten here: the caller gives
/// each back. A setting another resource still holds is not given back.
pub(crate) fn taken_back(resource: Option<&str>) -> Vec<Setting> {
    let mut book = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(resource) = resource else {
        let all: BTreeSet<Setting> = std::mem::take(&mut *book).into_values().flatten().collect();
        return all.into_iter().collect();
    };
    let Some(left) = book.remove(resource) else {
        return Vec::new();
    };
    left.into_iter()
        .filter(|setting| !book.values().any(|held| held.contains(setting)))
        .collect()
}

/// Whether a resource holds `setting` of the player's own person now.
pub(crate) fn held(setting: Setting) -> bool {
    let book = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    book.values().any(|held| held.contains(&setting))
}

/// The call that gives `setting` of `ped` back as a fresh game has it.
pub(crate) fn back(setting: Setting, ped: &Value) -> (&'static NamedNative, Vec<Value>) {
    match setting {
        Setting::Hidden => (
            native!("SET_ENTITY_VISIBLE"),
            vec![ped.clone(), json!(true)],
        ),
        Setting::Frozen => (
            native!("FREEZE_ENTITY_POSITION"),
            vec![ped.clone(), json!(false)],
        ),
        Setting::Invincible => (
            native!("SET_ENTITY_INVINCIBLE"),
            vec![ped.clone(), json!(false)],
        ),
        Setting::NoCollision => (
            native!("SET_ENTITY_COLLISION"),
            vec![ped.clone(), json!(true), json!(true), json!(true)],
        ),
        Setting::SeeThrough => (native!("RESET_ENTITY_ALPHA"), vec![ped.clone()]),
        Setting::Unhurtable => (
            native!("SET_ENTITY_CAN_BE_DAMAGED"),
            vec![ped.clone(), json!(true)],
        ),
        Setting::Proofs => (
            native!("SET_ENTITY_PROOFS"),
            vec![ped.clone(), json!(NO_PROOFS), json!(false)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A person, as natives give it.
    const PED: &str = "00000001000000020000000300000004";

    fn wire(name: &str, args: &[Value]) -> Option<(Setting, bool)> {
        let native = romevi_natives::table().find(name).expect("in the table");
        let wire = romevi_natives::prepare(native, args).expect("arguments it takes");
        change(native, &wire)
    }

    #[test]
    fn each_native_is_read_as_a_change_or_a_putting_back() {
        let ped = json!(PED);
        let cases = [
            (
                "SET_ENTITY_VISIBLE",
                vec![json!(false)],
                Setting::Hidden,
                true,
            ),
            (
                "SET_ENTITY_VISIBLE",
                vec![json!(true)],
                Setting::Hidden,
                false,
            ),
            (
                "FREEZE_ENTITY_POSITION",
                vec![json!(true)],
                Setting::Frozen,
                true,
            ),
            (
                "SET_ENTITY_INVINCIBLE",
                vec![json!(1)],
                Setting::Invincible,
                true,
            ),
            (
                "SET_ENTITY_COLLISION",
                vec![json!(true), json!(false), json!(true)],
                Setting::NoCollision,
                true,
            ),
            (
                "SET_ENTITY_COLLISION",
                vec![json!(true), json!(true), json!(false)],
                Setting::NoCollision,
                false,
            ),
            (
                "SET_ENTITY_ALPHA",
                vec![json!(100), json!(false)],
                Setting::SeeThrough,
                true,
            ),
            (
                "SET_ENTITY_ALPHA",
                vec![json!(OPAQUE), json!(false)],
                Setting::SeeThrough,
                false,
            ),
            ("RESET_ENTITY_ALPHA", vec![], Setting::SeeThrough, false),
            (
                "SET_ENTITY_CAN_BE_DAMAGED",
                vec![json!(false)],
                Setting::Unhurtable,
                true,
            ),
            (
                "SET_ENTITY_PROOFS",
                vec![json!(4), json!(false)],
                Setting::Proofs,
                true,
            ),
            (
                "SET_ENTITY_PROOFS",
                vec![json!(NO_PROOFS), json!(false)],
                Setting::Proofs,
                false,
            ),
        ];
        for (name, rest, setting, changed) in cases {
            let args: Vec<Value> = std::iter::once(ped.clone()).chain(rest).collect();
            assert_eq!(
                wire(name, &args),
                Some((setting, changed)),
                "{name} {args:?}"
            );
        }
        assert_eq!(wire("IS_PED_IN_ANY_VEHICLE", &[ped, json!(false)]), None);
    }

    #[test]
    fn every_give_back_is_a_putting_back_of_its_setting() {
        let ped = json!(PED);
        for setting in [
            Setting::Hidden,
            Setting::Frozen,
            Setting::Invincible,
            Setting::NoCollision,
            Setting::SeeThrough,
            Setting::Unhurtable,
            Setting::Proofs,
        ] {
            let (named, args) = back(setting, &ped);
            let native = crate::game::natives::NativeName::native(named).expect("in the table");
            let wire = romevi_natives::prepare(native, &args).expect("arguments it takes");
            assert_eq!(change(native, &wire), Some((setting, false)), "{setting:?}");
        }
    }

    #[test]
    fn what_a_stopped_resource_left_is_given_back_once_unless_another_still_holds_it() {
        // The one test that touches the shared book, so no other test races it.
        taken_back(None);
        keep("ghost", Setting::Hidden, true);
        keep("ghost", Setting::Frozen, true);
        keep("ghost", Setting::Invincible, true);
        keep("ghost", Setting::Invincible, false);
        keep("cells", Setting::Frozen, true);
        assert_eq!(taken_back(Some("ghost")), [Setting::Hidden]);
        assert!(taken_back(Some("ghost")).is_empty());
        assert!(taken_back(Some("shops")).is_empty());
        assert_eq!(taken_back(Some("cells")), [Setting::Frozen]);
        // The session ended: every resource's.
        keep("ghost", Setting::SeeThrough, true);
        keep("cells", Setting::SeeThrough, true);
        keep("cells", Setting::Proofs, true);
        assert_eq!(taken_back(None), [Setting::SeeThrough, Setting::Proofs]);
        assert!(taken_back(None).is_empty());
    }
}
