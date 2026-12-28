// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' map boxes as the server keeps them: who is told, late joiners, a stop, the limit.
use super::Book;
use romevi_session::order::{MAX_MAP_BOUNDS, MapBounds, MapBox, Order};

/// A box far from the game's own world, still on the map.
const ISLAND: MapBox = [[27_000.0, -29_000.0, -50.0], [29_500.0, -26_000.0, 800.0]];
/// A box of another resource.
const REEF: MapBox = [[-29_000.0, 20_000.0, -100.0], [-28_000.0, 21_000.0, 50.0]];

/// The map bounds orders queued, as (game, boxes).
fn taken(book: &mut Book) -> Vec<(u64, Vec<MapBox>)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::MapBounds(MapBounds { boxes }) => Some((game, boxes)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_game_is_told_the_whole_list_and_a_stop_sends_the_shorter_one() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    assert!(book.set_map_bounds("island", ISLAND));
    assert_eq!(taken(&mut book), [(1, vec![ISLAND]), (2, vec![ISLAND])]);
    assert!(book.set_map_bounds("reef", REEF));
    assert_eq!(
        taken(&mut book),
        [(1, vec![ISLAND, REEF]), (2, vec![ISLAND, REEF])]
    );
    // The same box again changes nothing, and tells nobody.
    assert!(book.set_map_bounds("reef", REEF));
    assert!(taken(&mut book).is_empty());
    // A game entering later is told every box.
    book.show_map_bounds(3);
    assert_eq!(taken(&mut book), [(3, vec![ISLAND, REEF])]);
    // The island stops: the others hear the list without it.
    book.stop_map_bounds_of("island");
    assert_eq!(taken(&mut book), [(1, vec![REEF]), (2, vec![REEF])]);
    assert_eq!(book.map_bounds_of("island"), None);
    // The last one is cleared: every game hears an empty list; a stop after it says nothing.
    assert!(book.clear_map_bounds("reef"));
    assert_eq!(taken(&mut book), [(1, vec![]), (2, vec![])]);
    assert!(!book.clear_map_bounds("reef"));
    book.stop_map_bounds_of("reef");
    book.show_map_bounds(4);
    assert!(taken(&mut book).is_empty(), "nothing kept: nothing to tell");
}

#[test]
fn setting_again_replaces_the_resource_s_box() {
    let mut book = Book::default();
    book.spawned.insert(1);
    book.set_map_bounds("island", ISLAND);
    taken(&mut book);
    assert!(book.set_map_bounds("island", REEF));
    assert_eq!(taken(&mut book), [(1, vec![REEF])]);
    assert_eq!(book.map_bounds_of("island"), Some(REEF));
}

#[test]
fn the_server_keeps_a_bounded_number_of_boxes() {
    let mut book = Book::default();
    for index in 0..MAX_MAP_BOUNDS {
        assert!(book.set_map_bounds(&format!("map{index}"), ISLAND));
    }
    assert!(!book.set_map_bounds("one_more", ISLAND));
    assert!(
        book.set_map_bounds("map0", REEF),
        "one it keeps can still change"
    );
}

/// Through the script API: bad boxes raise, the limit is a reason, a set replaces, a stop gives
/// the box back, and far places on the map are taken.
#[test]
fn a_resource_declares_its_map_and_the_box_goes_when_it_stops() {
    use crate::resources::tests::Fixture;
    let fixture = Fixture::new();
    fixture.resource(
        "island",
        "scripts = ['server.lua']",
        "assert(Map.GetBounds() == nil)
        assert(Map.SetBounds(Vector3(28000, -29000, -50), Vector3(29500, -26000, 800)))
        assert(Map.SetBounds(Vector3(27000, -29000, -50), Vector3(29500, -26000, 800)), 'set again')
        local low, high = Map.GetBounds()
        assert(low.x == 27000 and high.z == 800)
        local all = Map.GetAllBounds()
        assert(#all == 1 and all[1].resource == 'island' and all[1].high.y == -26000)
        assert(not pcall(Map.SetBounds, Vector3(5, 0, 0), Vector3(0, 0, 0)), 'low over high raises')
        assert(not pcall(Map.SetBounds, Vector3(0, 0, 0), Vector3(30001, 0, 0)), 'off the map raises')
        assert(not pcall(Map.SetBounds, Vector3(0, 0, 0 / 0), Vector3(1, 1, 1)), 'not a number raises')
        assert(not pcall(Map.SetBounds, 'here', Vector3(1, 1, 1)), 'not a vector raises')
        assert(Map.HideObject('p_bench', Vector3(29000, -29000, 50)), 'a far place is on the map')",
    );
    fixture.resource(
        "spare",
        "scripts = ['server.lua']",
        "assert(Map.ClearBounds() == false)",
    );
    let mut host = fixture.host(&["island", "spare"]);
    assert_eq!(host.runtime.names(), ["island", "spare"]);
    assert_eq!(
        super::book(&host.book).map_bounds_of("island"),
        Some([[27_000.0, -29_000.0, -50.0], [29_500.0, -26_000.0, 800.0]])
    );
    host.console("stop island").unwrap();
    assert_eq!(super::book(&host.book).map_bounds_of("island"), None);
}

#[test]
fn past_the_most_boxes_a_resource_hears_limit() {
    use crate::resources::tests::Fixture;
    let fixture = Fixture::new();
    fixture.resource("first", "scripts = ['server.lua']", "");
    fixture.resource(
        "late",
        "scripts = ['server.lua']",
        "local ok, why = Map.SetBounds(Vector3(0, 0, 0), Vector3(1, 1, 1))
        assert(ok == false and why == 'limit', 'refused for the limit')",
    );
    let mut host = fixture.host(&["first"]);
    {
        let mut book = super::book(&host.book);
        for index in 0..MAX_MAP_BOUNDS {
            book.set_map_bounds(&format!("map{index}"), REEF);
        }
    }
    host.console("start late").unwrap();
    assert_eq!(host.runtime.names(), ["first", "late"]);
}
