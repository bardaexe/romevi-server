// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The wardrobe table: a small table read, its problems found, and the shipped table read whole
//! and checked against the framework's every-style table.

use super::{Table, WARDROBES_TABLE, parse};
use crate::resources::api::wardrobe::{Dressed, categories, outfits, pieces, variants};
use std::collections::BTreeSet;

/// The guide's two street bodies (a man and a woman).
const STREET_BODIES: [u64; 2] = [0xF696_E2E6_6386_F821, 0xF78B_B15D_0A04_C78B];
/// The hash of `hair`.
const HAIR: u32 = 0x864B_03AE;
/// A frog of the catalog (`cra_frog_bullamerican_m_00`): no person.
const FROG: &str = "cra_frog_bullamerican_m_00";
/// How many pieces of the categories of styles (hair, make-up, tattoos, piercings, grills, nails
/// and their colours) are neither of the item database nor in the framework's every-style table:
/// the framework has no model to load for them, so they go on only while a person who wears them
/// is around. Measured (1,810 of them are the catalog's styles, the rest piercings, grills and
/// nails); it may only shrink.
const STYLES_NOT_BROUGHT: usize = 2170;
/// The framework's every-style table, read at test time from its own path (GPL-3.0-only, from
/// ExtendedShops): only compared with, never copied.
const KIT_MODELS: &str = "../romevi-game/src/every_style/data/kit_models.txt";

const SMALL: &str = "# a comment
[categories]
864b03ae\thair\thair\t-\te
2e3ff261\ttattooarmsleevelt\ttattoo\tLeft arm\tes
00000010\t-\tclothing\t-\t-
[pieces]
00000001\t0\td
00000002\t0\t-
00000003\t1\t-
00000004\t2\t-
00000005\t2\t-
[wardrobes]
0,3-4
4
[models]
0000000000000020\t0\th
0000000000000030\t1\t-
[variants]
0000000000000020\t2:00000007,00000009
[outfits]
0000000000000020\tabcd0001\tp\t2,0\t0:1
0000000000000030\tabcd0002\t-\t0\t-
";

fn small() -> Table {
    parse(SMALL).expect("the small table reads")
}

#[test]
fn a_small_table_reads() {
    let table = small();
    assert_eq!((table.model_count(), table.piece_count()), (2, 5));
    let person = table.model(0x20).expect("a person");
    assert!(person.person);
    assert_eq!(table.own(person), [0, 3, 4]);
    assert_eq!(person.outfits[0].pieces, [4, 0]);
    assert!(person.outfits[0].picked);
    assert_eq!(table.category_of_key(4), Some(0x10));
    assert_eq!(table.category_of_key(9), None);
    assert!(table.of_database(0) && !table.of_database(1));
    assert_eq!(table.categories[1].zone.as_deref(), Some("Left arm"));
    assert!(table.categories[1].several && table.categories[1].every_body);
}

#[test]
fn a_person_lists_the_styles_of_others_after_its_own() {
    let table = small();
    assert_eq!(pieces(&table, 0x20, HAIR, false), [1, 2]);
    assert_eq!(pieces(&table, 0x20, HAIR, true), [1]);
    assert_eq!(pieces(&table, 0x20, 0x2E3F_F261, false), [3]);
    // Not a person: its own only.
    assert!(pieces(&table, 0x30, HAIR, false).is_empty());
    assert_eq!(pieces(&table, 0x30, 0x10, false), [5]);
    let listed = categories(&table, 0x20);
    let counts: Vec<(u32, usize, usize)> = listed
        .iter()
        .map(|row| (row.category.hash, row.count, row.own))
        .collect();
    assert_eq!(counts, [(HAIR, 2, 1), (0x2E3F_F261, 1, 0), (0x10, 2, 2)]);
    assert_eq!(
        outfits(&table, 0x20),
        [Dressed {
            name: 0xABCD_0001,
            picked: true,
            pieces: vec![5, 1],
            variants: vec![(5, 9)],
        }]
    );
    assert!(outfits(&table, 0x30)[0].variants.is_empty());
}

#[test]
fn a_piece_lists_its_other_colours() {
    let table = small();
    assert_eq!(variants(&table, 0x20, 5), [7, 9]);
    assert!(
        variants(&table, 0x20, 1).is_empty(),
        "its normal colour only"
    );
    assert!(variants(&table, 0x30, 5).is_empty(), "another model's");
    assert!(variants(&table, 0x99, 5).is_empty(), "an unknown model");
}

#[test]
fn problems_name_their_line() {
    let cases = [
        (SMALL.replace("0,3-4", "0,3-9"), "line 13"),
        (SMALL.replace("00000004\t2", "00000004\t7"), "line 10"),
        (SMALL.replace("\tp\t2,0", "\tp\t2,9"), "line 21"),
        (SMALL.replace("[pieces]", "[models]"), "line 6"),
        (
            SMALL.replace("0000000000000030\t1", "0000000000000030\t5"),
            "line 17",
        ),
        (SMALL.replace("[outfits]\n", ""), "line 20"),
        (SMALL.replace("2:00000007", "5:00000007"), "line 19"),
        (SMALL.replace("2:00000007", "2:00000000"), "line 19"),
        (SMALL.replace("\t0:1", "\t0:2"), "line 21"),
        (SMALL.replace("\t0:1", "\t3:1"), "line 21"),
    ];
    for (text, line) in cases {
        let problem = parse(&text).expect_err("a bad table");
        assert!(problem.starts_with(line), "{problem}");
    }
    let cut = SMALL.split("[outfits]").next().unwrap();
    assert!(parse(cut).unwrap_err().contains("[outfits]"));
}

#[test]
fn the_shipped_table_reads_whole() {
    let table = parse(WARDROBES_TABLE).expect("the shipped table reads");
    assert!(table.model_count() > 2_700, "{}", table.model_count());
    for body in STREET_BODIES {
        let found = table.model(body).expect("a street body");
        assert!(found.person);
        let hair = categories(&table, body)
            .into_iter()
            .find(|row| row.category.hash == HAIR)
            .expect("a hair category");
        assert!(hair.count > hair.own, "{} {}", hair.count, hair.own);
        // Its outfits are skins: at most 64 pieces, none 0, none twice.
        let dressed = outfits(&table, body);
        for outfit in &dressed {
            let skin = romevi_session::Look::with_variants(
                body,
                outfit.pieces.clone(),
                outfit.variants.clone(),
            );
            skin.check().expect("an outfit is a skin");
        }
        assert!(dressed.iter().any(|outfit| !outfit.variants.is_empty()));
    }
    let frog = romevi_natives::model_key(FROG);
    assert_eq!(frog, 0xE5AC_21F0_19D0_FEAB);
    assert!(!table.model(frog).expect("a frog").person);
    for row in categories(&table, frog) {
        assert_eq!(row.count, row.own);
    }
}

#[test]
fn no_category_lists_fewer_than_its_own() {
    let table = parse(WARDROBES_TABLE).expect("the shipped table reads");
    for body in STREET_BODIES {
        for row in categories(&table, body) {
            assert!(row.own <= row.count);
            let listed = pieces(&table, body, row.category.hash, false);
            assert_eq!(listed.len(), row.count);
            assert_eq!(listed.iter().collect::<BTreeSet<_>>().len(), listed.len());
        }
    }
}

/// The styles of the every-style table: every key after a line's first field.
fn every_style_kits() -> BTreeSet<u32> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(KIT_MODELS);
    let text = std::fs::read_to_string(&path).expect("the every-style table");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(|line| line.split_whitespace().skip(1))
        .map(|kit| u32::from_str_radix(kit, 16).expect("a kit in hex"))
        .collect()
}

#[test]
fn the_every_style_table_and_the_wardrobes_agree() {
    let table = parse(WARDROBES_TABLE).expect("the shipped table reads");
    let kits = every_style_kits();
    let mut not_brought = 0;
    for (index, category) in table.categories.iter().enumerate() {
        if !category.every_body {
            continue;
        }
        let listed: Vec<BTreeSet<u32>> = STREET_BODIES
            .iter()
            .map(|&body| {
                pieces(&table, body, category.hash, false)
                    .into_iter()
                    .collect()
            })
            .collect();
        for &piece in table.members(index) {
            let key = table.key(piece);
            if kits.contains(&key) {
                assert!(listed.iter().all(|list| list.contains(&key)), "{key:08X}");
            } else if !table.of_database(piece) {
                not_brought += 1;
            }
        }
    }
    assert!(
        not_brought <= STYLES_NOT_BROUGHT,
        "{not_brought} styles are not brought in"
    );
}
