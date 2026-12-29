// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order a skin's pieces go on in. The game keeps about two dozen pieces on one person and drops
//! the rest in silence. Two of three of its own outfits have more, and in many of them the trousers and the
//! shirt come last, behind twenty marks and shadows of the skin. So what a person would be missed without goes
//! first: the body, the face and hair, the clothes, then what is worn on them, then make-up and tattoos, then
//! the rest. In every outfit of the game the first three fit. Two pieces of one category keep their order: the
//! later one is worn.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use super::table::WARDROBES_TABLE;

/// The categories whose group in the table is `other`, by the word their hash is of, and when they go on.
const WORDS: [(&str, Turn); 17] = [
    ("coats", Turn::Clothes),
    ("bodyuppers", Turn::Body),
    ("bodylowers", Turn::Body),
    ("skintone", Turn::Body),
    ("aprons", Turn::Worn),
    ("armorarm", Turn::Worn),
    ("armorleg", Turn::Worn),
    ("backpacks", Turn::Worn),
    ("badges", Turn::Worn),
    ("beltbuckles", Turn::Worn),
    ("holstersleg", Turn::Worn),
    ("holstersshoulder", Turn::Worn),
    ("neckwear", Turn::Worn),
    ("patches", Turn::Worn),
    ("pins", Turn::Worn),
    ("slings", Turn::Worn),
    ("suspenders", Turn::Worn),
];

/// When a piece goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    Body,
    Head,
    Clothes,
    Worn,
    Drawn,
    Rest,
}

/// The pieces that do not go on last. Read from the table's first two sections only: the whole table is
/// large, and most servers never ask for it.
static TURNS: LazyLock<BTreeMap<u32, Turn>> = LazyLock::new(|| turns(WARDROBES_TABLE));

/// `pieces` in the order they go on.
pub(crate) fn in_order(mut pieces: Vec<u32>) -> Vec<u32> {
    pieces.sort_by_key(|piece| TURNS.get(piece).copied().unwrap_or(Turn::Rest));
    pieces
}

fn turns(table: &str) -> BTreeMap<u32, Turn> {
    let hex = |field: &str| u32::from_str_radix(field, 16).ok();
    let words = WORDS.map(|(word, turn)| (romevi_natives::joaat(word), turn));
    let rows = |section: &str| {
        let after = table.split_once(section).map_or("", |(_, after)| after);
        after
            .lines()
            .skip(1)
            .take_while(|row| !row.starts_with('['))
            .map(|row| row.split('\t').collect::<Vec<&str>>())
    };
    let categories: Vec<Turn> = rows("\n[categories]")
        .map(|row| {
            let hash = row.first().and_then(|field| hex(field));
            let known = words.iter().find(|(word, _)| Some(*word) == hash);
            match (known, row.get(2)) {
                (Some((_, turn)), _) => *turn,
                (None, Some(&"clothing")) => Turn::Clothes,
                (None, Some(&"face" | &"hair")) => Turn::Head,
                (None, Some(&"jewellery")) => Turn::Worn,
                (None, Some(&"makeup" | &"tattoo")) => Turn::Drawn,
                _ => Turn::Rest,
            }
        })
        .collect();
    rows("\n[pieces]")
        .filter_map(|row| {
            let turn = *categories.get(hex(row.get(1)?)? as usize)?;
            (turn != Turn::Rest).then_some((hex(row[0])?, turn))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::table;
    use super::*;

    /// The pieces that go on ahead of the rest (`FIRST_PIECES` of the client's dresser).
    const MOST: usize = 23;

    #[test]
    fn every_outfit_of_the_game_has_its_clothes_among_the_pieces_that_go_on() {
        let table = table::shipped();
        for piece in 0..table.piece_count() as u32 {
            let turn = TURNS.get(&table.key(piece)).copied();
            let group = &table.categories[table.category_of(piece)].group;
            assert_eq!(
                turn == Some(Turn::Clothes),
                group == "clothing" || is_coat(table, piece)
            );
        }
        for outfit in table.outfits() {
            let keys = outfit
                .pieces
                .iter()
                .map(|&piece| table.key(piece))
                .collect();
            let late = in_order(keys).split_off(MOST.min(outfit.pieces.len()));
            for key in late {
                assert_ne!(TURNS.get(&key), Some(&Turn::Clothes), "{:08X}", outfit.name);
            }
        }
    }

    fn is_coat(table: &table::Table, piece: u32) -> bool {
        table.categories[table.category_of(piece)].hash == romevi_natives::joaat("coats")
    }

    /// The first two pieces of the category `word`.
    fn two_of(word: &str) -> [u32; 2] {
        let table = table::shipped();
        let category = table.category_index(romevi_natives::joaat(word)).unwrap();
        [0, 1].map(|at| table.key(table.members(category)[at]))
    }

    #[test]
    fn pieces_of_one_category_and_unknown_ones_keep_their_order() {
        let [first, second] = two_of("tshirts");
        assert_eq!(in_order(vec![9, second, 5, first]), [second, first, 9, 5]);
    }

    #[test]
    fn the_body_the_head_and_the_clothes_go_on_first() {
        let [body, trousers, head] = ["bodylowers", "pants", "heads"].map(|word| two_of(word)[0]);
        let ordered = in_order(vec![7, trousers, head, body]);
        assert_eq!(ordered, [body, head, trousers, 7]);
    }
}
