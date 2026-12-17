// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' shared data apart from Lua: entries, persistence by the latest setting, the
//! changes told, and the limits.
use super::*;

/// A moment for the store's rows.
const NOW: i64 = 1_800_000_000;
/// The player of these tests, and their account.
const PLAYER: u64 = 3;
const ACCOUNT: &str = "acc-3";

fn setting<'a>(key: &'a str, value: Option<&str>, persist: bool) -> Setting<'a> {
    Setting {
        player: PLAYER,
        key,
        value: value.map(str::to_owned),
        persist,
        resource: "jobs",
    }
}

fn joined(store: &Store) -> Shelf {
    let mut shelf = Shelf::default();
    shelf.joined(PLAYER, Some(ACCOUNT), store.load(ACCOUNT).unwrap());
    shelf
}

#[test]
fn the_latest_setting_of_a_key_decides_whether_it_is_saved() {
    let store = Store::memory().unwrap();
    let mut shelf = joined(&store);
    shelf
        .set(setting("job", Some("\"police\""), true), Some(&store), NOW)
        .unwrap();
    assert_eq!(
        store.load(ACCOUNT).unwrap(),
        vec![("job".to_owned(), "\"police\"".to_owned())]
    );
    // Set again without persist: kept for the visit, forgotten in the store.
    shelf
        .set(setting("job", Some("\"medic\""), false), Some(&store), NOW)
        .unwrap();
    assert!(store.load(ACCOUNT).unwrap().is_empty());
    let entry = shelf.get(PLAYER, "job").unwrap();
    assert_eq!(
        (entry.value.as_str(), entry.persisted),
        ("\"medic\"", false)
    );

    // Saved again, the player leaves and joins: it comes back, persisted.
    shelf
        .set(setting("job", Some("\"chef\""), true), Some(&store), NOW)
        .unwrap();
    shelf
        .set(setting("seen", Some("true"), false), Some(&store), NOW)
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
        .set(setting("level", Some("1"), false), Some(&store), NOW)
        .unwrap();
    shelf
        .set(setting("level", Some("2"), false), Some(&store), NOW)
        .unwrap();
    // The same value and persistence again: no change.
    shelf
        .set(setting("level", Some("2"), false), Some(&store), NOW)
        .unwrap();
    // The same value, now saved: a change.
    shelf
        .set(setting("level", Some("2"), true), Some(&store), NOW)
        .unwrap();
    shelf
        .set(setting("level", None, false), Some(&store), NOW)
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
            .set(setting(key, Some("1"), key != "b"), Some(&store), NOW)
            .unwrap();
    }
    shelf.changes.clear();
    shelf.clear(PLAYER, "jobs", Some(&store), NOW).unwrap();
    assert!(store.load(ACCOUNT).unwrap().is_empty());
    assert_eq!(shelf.changes.len(), 3);
    assert!(shelf.players[&PLAYER].entries.is_empty());
    assert_eq!(shelf.clear(99, "jobs", Some(&store), NOW), Err("gone"));
}

#[test]
fn refusals_change_nothing() {
    let store = Store::memory().unwrap();
    let mut shelf = Shelf::default();
    assert_eq!(
        shelf.set(setting("job", Some("1"), false), Some(&store), NOW),
        Err("gone")
    );
    // A player without a portal account keeps data for the visit, never saved.
    shelf.joined(PLAYER, None, Vec::new());
    assert_eq!(
        shelf.set(setting("job", Some("1"), true), Some(&store), NOW),
        Err("no-account")
    );
    assert!(shelf.get(PLAYER, "job").is_none());
    shelf
        .set(setting("job", Some("1"), false), Some(&store), NOW)
        .unwrap();
    // No store (a server without one): a saved entry cannot be kept.
    let mut shelf = joined(&store);
    assert_eq!(
        shelf.set(setting("job", Some("1"), true), None, NOW),
        Err("storage")
    );
    assert!(shelf.get(PLAYER, "job").is_none());
    // At most MAX_KEYS keys; changing one that is there still works.
    for index in 0..MAX_KEYS {
        let key = format!("k{index}");
        shelf
            .set(setting(&key, Some("1"), false), Some(&store), NOW)
            .unwrap();
    }
    assert_eq!(
        shelf.set(setting("one-more", Some("1"), false), Some(&store), NOW),
        Err("limit")
    );
    shelf
        .set(setting("k0", Some("2"), false), Some(&store), NOW)
        .unwrap();
    assert_eq!(shelf.changes.len(), MAX_KEYS + 1);
}
