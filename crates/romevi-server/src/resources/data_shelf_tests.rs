// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shelf of shared data apart from Lua: entries, persistence by the latest setting (the
//! players' store), the changes told, the limits, and a holder that never saves (an entity's).
use super::*;
use crate::resources::api::player::data::Saved;
use crate::store::player_data::Store;

/// A moment for the store's rows.
const NOW: i64 = 1_800_000_000;
/// The player of these tests, and their account.
const PLAYER: u64 = 3;
const ACCOUNT: &str = "acc-3";

fn setting<'a>(key: &'a str, value: Option<&str>, persist: bool) -> Setting<'a, u64> {
    Setting {
        holder: PLAYER,
        key,
        value: value.map(str::to_owned),
        persist,
        resource: "jobs",
    }
}

/// The players' store at [`NOW`].
fn saved(store: &Store) -> Saved<'_> {
    Saved { store, now: NOW }
}

fn joined(store: &Store) -> Shelf<u64> {
    let mut shelf = Shelf::<u64>::default();
    shelf.joined(PLAYER, Some(ACCOUNT), store.load(ACCOUNT).unwrap());
    shelf
}

#[test]
fn the_latest_setting_of_a_key_decides_whether_it_is_saved() {
    let store = Store::memory().unwrap();
    let mut shelf = joined(&store);
    shelf
        .set(
            setting("job", Some("\"police\""), true),
            Some(&saved(&store)),
        )
        .unwrap();
    assert_eq!(
        store.load(ACCOUNT).unwrap(),
        vec![("job".to_owned(), "\"police\"".to_owned())]
    );
    // Set again without persist: kept for the visit, forgotten in the store.
    shelf
        .set(
            setting("job", Some("\"medic\""), false),
            Some(&saved(&store)),
        )
        .unwrap();
    assert!(store.load(ACCOUNT).unwrap().is_empty());
    let entry = shelf.get(PLAYER, "job").unwrap();
    assert_eq!(
        (entry.value.as_str(), entry.persisted),
        ("\"medic\"", false)
    );

    // Saved again, the player leaves and joins: it comes back, persisted.
    shelf
        .set(setting("job", Some("\"chef\""), true), Some(&saved(&store)))
        .unwrap();
    shelf
        .set(setting("seen", Some("true"), false), Some(&saved(&store)))
        .unwrap();
    shelf.left(PLAYER);
    assert!(shelf.get(PLAYER, "job").is_none());
    let shelf = joined(&store);
    let entry = shelf.get(PLAYER, "job").unwrap();
    assert_eq!((entry.value.as_str(), entry.persisted), ("\"chef\"", true));
    assert!(shelf.get(PLAYER, "seen").is_none());
}

#[test]
fn changes_are_told_once_each_with_the_old_value() {
    let store = Store::memory().unwrap();
    let mut shelf = joined(&store);
    shelf
        .set(setting("level", Some("1"), false), Some(&saved(&store)))
        .unwrap();
    shelf
        .set(setting("level", Some("2"), false), Some(&saved(&store)))
        .unwrap();
    // The same value and persistence again: no change.
    shelf
        .set(setting("level", Some("2"), false), Some(&saved(&store)))
        .unwrap();
    // The same value, now saved: a change.
    shelf
        .set(setting("level", Some("2"), true), Some(&saved(&store)))
        .unwrap();
    shelf
        .set(setting("level", None, false), Some(&saved(&store)))
        .unwrap();
    let told: Vec<(Option<String>, Option<String>, bool)> = std::mem::take(&mut shelf.changes)
        .into_iter()
        .map(|change| (change.value, change.old, change.persisted))
        .collect();
    let text = |value: &str| Some(value.to_owned());
    assert_eq!(
        told,
        vec![
            (text("1"), None, false),
            (text("2"), text("1"), false),
            (text("2"), text("2"), true),
            (None, text("2"), false),
        ]
    );
    assert!(store.load(ACCOUNT).unwrap().is_empty());
}

#[test]
fn clearing_forgets_every_key_and_what_was_saved() {
    let store = Store::memory().unwrap();
    let mut shelf = joined(&store);
    for key in ["a", "b", "c"] {
        shelf
            .set(setting(key, Some("1"), key != "b"), Some(&saved(&store)))
            .unwrap();
    }
    shelf.changes.clear();
    shelf.clear(PLAYER, "jobs", Some(&saved(&store))).unwrap();
    assert!(store.load(ACCOUNT).unwrap().is_empty());
    assert_eq!(shelf.changes.len(), 3);
    assert!(shelf.holders[&PLAYER].entries.is_empty());
    assert_eq!(shelf.clear(99, "jobs", Some(&saved(&store))), Err("gone"));
}

#[test]
fn refusals_change_nothing() {
    let store = Store::memory().unwrap();
    let mut shelf = Shelf::<u64>::default();
    assert_eq!(
        shelf.set(setting("job", Some("1"), false), Some(&saved(&store))),
        Err("gone")
    );
    // A player without a portal account keeps data for the visit, never saved.
    shelf.joined(PLAYER, None, Vec::new());
    assert_eq!(
        shelf.set(setting("job", Some("1"), true), Some(&saved(&store))),
        Err("no-account")
    );
    assert!(shelf.get(PLAYER, "job").is_none());
    shelf
        .set(setting("job", Some("1"), false), Some(&saved(&store)))
        .unwrap();
    // No store (a server without one): a saved entry cannot be kept.
    let mut shelf = joined(&store);
    assert_eq!(
        shelf.set(setting("job", Some("1"), true), None),
        Err("storage")
    );
    assert!(shelf.get(PLAYER, "job").is_none());
    // At most MAX_KEYS keys; changing one that is there still works.
    for index in 0..MAX_KEYS {
        let key = format!("k{index}");
        shelf
            .set(setting(&key, Some("1"), false), Some(&saved(&store)))
            .unwrap();
    }
    assert_eq!(
        shelf.set(setting("one-more", Some("1"), false), Some(&saved(&store))),
        Err("limit")
    );
    shelf
        .set(setting("k0", Some("2"), false), Some(&saved(&store)))
        .unwrap();
    assert_eq!(shelf.changes.len(), MAX_KEYS + 1);
}

/// An entity's holder: opened by its first value, never saved, and gone with all of it once it
/// left; the same id opened again starts empty.
#[test]
fn a_holder_without_saving_keeps_values_until_it_leaves() {
    const ENTITY: u64 = 1_048_577;
    let mut shelf = Shelf::<u64>::default();
    let entity = |key, value: Option<&str>| Setting {
        holder: ENTITY,
        key,
        value: value.map(str::to_owned),
        persist: false,
        resource: "garage",
    };
    assert_eq!(shelf.set(entity("owner", Some("1")), None), Err("gone"));
    assert!(!shelf.holds(ENTITY));
    shelf.open(ENTITY);
    shelf.set(entity("owner", Some("\"acc-1\"")), None).unwrap();
    // Opening it again keeps what it holds.
    shelf.open(ENTITY);
    assert_eq!(shelf.get(ENTITY, "owner").unwrap().value, "\"acc-1\"");
    assert!(!shelf.get(ENTITY, "owner").unwrap().persisted);
    // Without an account, persisting is refused even with nowhere to save.
    let mut persisted = entity("fuel", Some("1"));
    persisted.persist = true;
    assert_eq!(shelf.set(persisted, None), Err("no-account"));
    shelf.set(entity("fuel", Some("0.5")), None).unwrap();
    assert_eq!(shelf.entries(ENTITY).unwrap().len(), 2);
    shelf.clear(ENTITY, "garage", None).unwrap();
    assert!(shelf.entries(ENTITY).unwrap().is_empty());
    assert_eq!(shelf.take_changes().len(), 4);
    // A change not yet told goes with the holder.
    shelf.set(entity("owner", Some("2")), None).unwrap();
    shelf.left(ENTITY);
    assert!(shelf.take_changes().is_empty());
    assert!(shelf.entries(ENTITY).is_none());
    shelf.open(ENTITY);
    assert!(shelf.get(ENTITY, "owner").is_none());
}
