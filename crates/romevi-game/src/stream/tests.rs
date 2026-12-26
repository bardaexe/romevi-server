// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The routes against a fake game: its assets by 64-bit name, which are loaded, and what was
//! called.

use super::code::MAP_TYPES_TYPE;
use super::routes::{Back, Entry, Game, NO_ROOM, Offer, Outcome, Raw, Refusal, Routes, Slot};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Fake {
    /// The game's own assets: name -> slot.
    stock: BTreeMap<u64, Slot>,
    loaded: BTreeSet<Slot>,
    /// Paths the raw streamer refuses.
    unreadable: BTreeSet<String>,
    refuse_archetypes: bool,
    /// Free slots of the archetype store; none: not counted.
    archetype_room: Option<u32>,
    calls: Vec<String>,
    next_slot: Slot,
    /// What the slots hold that were written.
    entries: BTreeMap<Slot, Entry>,
}

/// What a stock slot holds in the fake game.
const STOCK: Entry = Entry {
    handle: 0x0123_4567,
    resource: true,
};

/// A fake 64-bit name: the path's stem, as bytes summed (enough for distinct test names).
fn name_of(path: &str) -> u64 {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let stem = leaf.split('.').next().unwrap_or(leaf);
    stem.bytes().map(u64::from).sum::<u64>() * 1000 + stem.len() as u64
}

impl Game for Fake {
    fn bind(&mut self, path: &str) -> Result<Raw, Refusal> {
        self.calls.push(format!("bind {path}"));
        if self.unreadable.contains(path) {
            return Err("the game would not take the file");
        }
        let type_id = if path.ends_with(".ztyp") {
            MAP_TYPES_TYPE
        } else {
            1
        };
        Ok(Raw {
            index: 7,
            type_id,
            hash32: 0,
            hash64: name_of(path),
            resource: true,
        })
    }

    fn find(&mut self, raw: &Raw) -> Result<Option<Slot>, Refusal> {
        Ok(self.stock.get(&raw.hash64).copied())
    }

    fn loaded(&mut self, slot: Slot) -> bool {
        self.loaded.contains(&slot)
    }

    fn room(&mut self, raw: &Raw) -> Result<u32, Refusal> {
        match self.archetype_room {
            Some(room) if raw.type_id == MAP_TYPES_TYPE => Ok(room),
            _ => Ok(u32::MAX),
        }
    }

    fn add(&mut self, raw: &Raw) -> Result<Slot, Refusal> {
        if raw.type_id == MAP_TYPES_TYPE
            && let Some(room) = self.archetype_room.as_mut()
        {
            *room = room
                .checked_sub(1)
                .expect("registered with no room: the game stops");
        }
        self.next_slot += 1;
        self.calls.push(format!("add {}", raw.hash64));
        Ok(1000 + self.next_slot)
    }

    fn entry(&mut self, slot: Slot) -> Result<Entry, Refusal> {
        Ok(self.entries.get(&slot).copied().unwrap_or(STOCK))
    }

    fn point(&mut self, slot: Slot, entry: Entry) -> Result<(), Refusal> {
        self.calls.push(format!("point {slot}"));
        self.entries.insert(slot, entry);
        Ok(())
    }

    fn request_archetypes(&mut self, slot: Slot) -> Result<(), Refusal> {
        self.calls.push(format!("archetypes {slot}"));
        if self.refuse_archetypes {
            return Err("the game refused the archetype request");
        }
        Ok(())
    }
}

fn offer<'a>(key: &'a str, hash: &'a str, path: &'a str, replace: bool) -> Offer<'a> {
    Offer {
        key,
        hash,
        path,
        replace,
        archetypes: path.ends_with(".ztyp"),
    }
}

#[test]
fn a_new_name_is_added_and_archetypes_are_requested_after() {
    let mut game = Fake::default();
    let mut routes = Routes::default();
    let shelf = offer("zdr:shelf", "a", "m/shelf.zdr", false);
    assert_eq!(routes.offer(&mut game, &shelf), Outcome::Added);
    let types = offer("ztyp:shelf", "b", "m/shelf.ztyp", false);
    assert_eq!(routes.offer(&mut game, &types), Outcome::Added);
    assert_eq!(
        game.calls,
        [
            "bind m/shelf.zdr",
            &format!("add {}", name_of("shelf")),
            "bind m/shelf.ztyp",
            &format!("add {}", name_of("shelf")),
            "archetypes 1002",
        ]
    );
    assert_eq!(routes.given(), 2);
}

#[test]
fn a_listed_stock_name_is_replaced_unless_it_is_loaded_and_an_unlisted_one_is_left() {
    let mut game = Fake::default();
    game.stock.insert(name_of("bench"), 40);
    game.stock.insert(name_of("sign"), 41);
    game.loaded.insert(41);
    let mut routes = Routes::default();
    assert_eq!(
        routes.offer(&mut game, &offer("ztd:bench", "a", "m/bench.ztd", false)),
        Outcome::NotListed
    );
    assert_eq!(
        routes.offer(&mut game, &offer("ztd:bench", "a", "m/bench.ztd", true)),
        Outcome::Replaced
    );
    assert_eq!(
        routes.offer(&mut game, &offer("ztd:sign", "c", "m/sign.ztd", true)),
        Outcome::Restart
    );
    assert!(game.calls.contains(&"point 40".to_owned()));
    assert!(!game.calls.iter().any(|call| call.starts_with("add")));
}

#[test]
fn a_file_given_stays_given_and_another_under_its_name_waits_for_a_restart() {
    let mut game = Fake::default();
    let mut routes = Routes::default();
    let first = offer("zdr:shelf", "a", "m/aaaa/shelf.zdr", false);
    assert_eq!(routes.offer(&mut game, &first), Outcome::Added);
    assert_eq!(routes.offer(&mut game, &first), Outcome::Already);
    let changed = offer("ZDR:Shelf", "b", "m/bbbb/shelf.zdr", false);
    assert_eq!(routes.offer(&mut game, &changed), Outcome::Differs);
    assert!(Outcome::Differs.after_restart() && Outcome::Already.live());
    // Nothing was bound for the second file: the game never sees it.
    assert_eq!(
        game.calls.iter().filter(|c| c.starts_with("bind")).count(),
        1
    );
}

#[test]
fn refusals_are_reported_and_leave_nothing_given() {
    let mut game = Fake {
        unreadable: BTreeSet::from(["m/bad.zdr".to_owned()]),
        refuse_archetypes: true,
        ..Fake::default()
    };
    let mut routes = Routes::default();
    assert!(matches!(
        routes.offer(&mut game, &offer("zdr:bad", "a", "m/bad.zdr", false)),
        Outcome::Refused(_)
    ));
    assert_eq!(routes.given(), 0);
    // An archetype file whose request fails is still given (the game holds it), and refused.
    assert!(matches!(
        routes.offer(&mut game, &offer("ztyp:t", "b", "m/t.ztyp", false)),
        Outcome::Refused(_)
    ));
    assert_eq!(routes.given(), 1);
}

#[test]
fn the_games_own_file_is_kept_and_put_back_only_while_the_asset_is_not_loaded() {
    let mut game = Fake::default();
    let slot = 40;
    game.stock.insert(name_of("bench"), slot);
    let mut routes = Routes::default();
    let bench = offer("ztd:bench", "a", "m/bench.ztd", true);
    assert_eq!(routes.take_back(&mut game, "ztd:bench"), Back::Nothing);
    assert_eq!(routes.loaded(&mut game, "m/shelf.ztd"), None);
    assert_eq!(routes.offer(&mut game, &bench), Outcome::Replaced);
    assert_ne!(game.entry(slot), Ok(STOCK));
    game.loaded.insert(slot);
    assert_eq!(routes.loaded(&mut game, "m/bench.ztd"), Some(true));
    assert_eq!(routes.take_back(&mut game, "ZTD:Bench"), Back::Loaded);
    assert_ne!(game.entry(slot), Ok(STOCK));
    game.loaded.clear();
    assert_eq!(routes.take_back(&mut game, "ZTD:Bench"), Back::Own);
    assert_eq!(game.entry(slot), Ok(STOCK));
    // Free again: the next server's file takes the slot, and the game's own is kept anew.
    assert_eq!(routes.given(), 0);
    assert_eq!(routes.offer(&mut game, &bench), Outcome::Replaced);
    assert_eq!(routes.take_back(&mut game, "ztd:bench"), Back::Own);
    assert_eq!(game.entry(slot), Ok(STOCK));
}

#[test]
fn a_file_added_under_a_new_name_is_never_taken_back() {
    let mut game = Fake::default();
    let mut routes = Routes::default();
    let shelf = offer("zdr:shelf", "a", "m/shelf.zdr", false);
    assert_eq!(routes.offer(&mut game, &shelf), Outcome::Added);
    assert_eq!(routes.take_back(&mut game, "zdr:shelf"), Back::Nothing);
    assert_eq!(routes.offer(&mut game, &shelf), Outcome::Already);
}

#[test]
fn a_full_archetype_table_refuses_without_registering_and_other_files_still_go() {
    let mut game = Fake {
        archetype_room: Some(1),
        ..Fake::default()
    };
    let mut routes = Routes::default();
    let first = offer("ztyp:first", "a", "m/first.ztyp", false);
    assert_eq!(routes.offer(&mut game, &first), Outcome::Added);
    let second = offer("ztyp:second", "b", "m/second.ztyp", false);
    assert_eq!(routes.offer(&mut game, &second), Outcome::Refused(NO_ROOM));
    assert_eq!(
        game.calls
            .iter()
            .filter(|call| call.starts_with("add"))
            .count(),
        1,
        "the second was never registered"
    );
    assert_eq!(routes.given(), 1);
    // A file of another type still goes; the one given before stays given.
    let model = offer("zdr:second", "c", "m/second.zdr", false);
    assert_eq!(routes.offer(&mut game, &model), Outcome::Added);
    assert_eq!(routes.offer(&mut game, &first), Outcome::Already);
}

#[test]
fn a_stock_archetype_file_replaced_needs_no_room() {
    let mut game = Fake {
        archetype_room: Some(0),
        ..Fake::default()
    };
    game.stock.insert(name_of("bench"), 40);
    let mut routes = Routes::default();
    let bench = offer("ztyp:bench", "a", "m/bench.ztyp", true);
    assert_eq!(routes.offer(&mut game, &bench), Outcome::Replaced);
}
