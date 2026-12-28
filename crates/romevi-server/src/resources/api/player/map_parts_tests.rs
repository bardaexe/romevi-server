// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's map parts as the server keeps them: who is told, late joiners, a stop.
use super::Book;
use super::map_parts::MAX_MAP_PARTS;
use romevi_session::order::{MapPart, Order};

/// The map part orders queued, as (game, part, shown).
fn taken(book: &mut Book) -> Vec<(u64, u64, Option<bool>)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::MapPart(MapPart { part, shown }) => Some((game, part, shown)),
            _ => None,
        })
        .collect()
}

/// A key past the signed 64-bit range, as the game's keys often are.
const UFO: u64 = 0xD2AC_78DD_CC22_801D;

#[test]
fn a_map_part_is_told_to_every_game_and_given_back_when_its_last_holder_stops() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    assert!(book.set_map_part("ufo", UFO, true));
    assert_eq!(
        taken(&mut book),
        [(1, UFO, Some(true)), (2, UFO, Some(true))]
    );
    assert!(book.set_map_part("ufo", 7, false));
    assert!(book.set_map_part("fair", 7, false));
    taken(&mut book);
    assert_eq!(book.map_part(UFO), Some(true));
    assert_eq!(book.map_part(8), None);
    // A game entering later is told each held part.
    book.show_map_parts(3);
    assert_eq!(
        taken(&mut book),
        [(3, 7, Some(false)), (3, UFO, Some(true))]
    );
    // The ufo stops: its own part is given back; the fair still holds the other.
    book.stop_map_parts_of("ufo");
    assert_eq!(taken(&mut book), [(1, UFO, None), (2, UFO, None)]);
    assert_eq!(book.map_part(7), Some(false));
    assert_eq!(book.map_part(UFO), None);
}

#[test]
fn a_reset_hands_the_part_to_the_holder_before() {
    let mut book = Book::default();
    book.spawned.insert(1);
    book.set_map_part("a", 5, true);
    book.set_map_part("b", 5, false);
    taken(&mut book);
    assert!(book.reset_map_part("b", 5));
    assert_eq!(taken(&mut book), [(1, 5, Some(true))]);
    assert!(!book.reset_map_part("b", 5), "b holds it no more");
    assert!(book.reset_map_part("a", 5));
    assert_eq!(taken(&mut book), [(1, 5, None)]);
}

#[test]
fn the_server_keeps_a_bounded_number_of_map_parts() {
    let mut book = Book::default();
    for part in 0..MAX_MAP_PARTS as u64 {
        assert!(book.set_map_part("many", part, true));
    }
    assert!(!book.set_map_part("many", u64::MAX, true));
    assert!(
        book.set_map_part("many", 0, false),
        "one it keeps can still change"
    );
}

/// Through the script API: what a resource holds of the game's world is given back when it
/// stops, and what a resource changed before its start failed is given back at once.
#[test]
fn a_resource_s_parts_and_hidden_objects_go_back_when_it_stops_or_fails_to_start() {
    use crate::resources::tests::Fixture;
    let fixture = Fixture::new();
    fixture.resource(
        "fair",
        "scripts = ['server.lua']",
        "assert(Map.SetPartShown('int_ufo_1', true))
        assert(Map.GetPartShown('int_ufo_1') == true)
        assert(Map.GetPartShown(12345) == nil)
        assert(Map.HideObject('p_bench', Vector3(1, 2, 3)))
        assert(Map.IsObjectHidden('p_bench', { x = 1, y = 2, z = 3 }))
        assert(not pcall(Map.SetPartShown, '', true), 'an empty name raises')
        assert(not pcall(Map.HideObject, 'p_bench', Vector3(0, 0, 99999)), 'off the map raises')",
    );
    fixture.resource(
        "broken",
        "scripts = ['server.lua']",
        "Map.SetPartShown('int_fair', false) Map.HideObject('p_lamp', Vector3(4, 5, 6)) error('broken')",
    );
    let mut host = fixture.host(&["fair", "broken"]);
    assert_eq!(host.runtime.names(), ["fair"]);
    let key = |name: &str| romevi_natives::model_key(name);
    {
        let book = super::book(&host.book);
        assert_eq!(book.map_part(key("int_ufo_1")), Some(true));
        assert!(book.scenery_hidden(key("p_bench"), [1.0, 2.0, 3.0]));
        assert_eq!(
            book.map_part(key("int_fair")),
            None,
            "the broken start's part went back"
        );
        assert!(!book.scenery_hidden(key("p_lamp"), [4.0, 5.0, 6.0]));
    }
    host.console("stop fair").unwrap();
    let book = super::book(&host.book);
    assert_eq!(book.map_part(key("int_ufo_1")), None);
    assert!(!book.scenery_hidden(key("p_bench"), [1.0, 2.0, 3.0]));
}
