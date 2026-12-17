// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! Fitting, on a kit store in memory.

use super::*;
use std::collections::HashMap;

/// The male grill model and the female one, the male shop grill's material set, and a set the
/// female grill model cannot draw.
const MALE_GRILL_MODEL: u64 = 0x2767_914A_D41E_AA07;
const FEMALE_GRILL_MODEL: u64 = 0x9B29_D574_E588_E437;
const MALE_SET: u64 = 0x010B_EF70_1CBA_F3B7;
/// A male hairstyle's model and the same for the female body (`hairbuzzcut_mr1_000`, `_fr1_000`).
const MALE_HAIR: u64 = 0xBD5C_390C_EE74_63CD;
const FEMALE_HAIR: u64 = 0x3E02_8212_980B_7A97;
/// The male hidden head piece, and Lucia's base lashes and their male pair.
const HIDDEN: u64 = 0xF1F9_72A2_338A_2A96;
const LUCIA_LASHES: u64 = 0x8EDB_7A29_D80D_ED8D;
const JASON_LASHES: u64 = 0xBF63_9A85_46D0_B208;

const GRILL_KIT: u32 = 0x10;
const HAIR_KIT: u32 = 0x20;
const VARIANT_KIT: u32 = 0x30;
const PLAIN_KIT: u32 = 0x40;
const LASH_KIT: u32 = 0x50;

#[derive(Default)]
struct Memory {
    records: HashMap<u32, Record>,
    words: HashMap<u64, Words>,
}

impl Memory {
    fn kit(&mut self, kit: u32, base: u32, parts: &[Words]) {
        let first = u64::from(kit) << 8;
        let mut at = Vec::new();
        for (index, words) in parts.iter().enumerate() {
            let place = first + index as u64 * 0x100;
            self.words.insert(place, *words);
            at.push(place);
        }
        self.records.insert(kit, Record { base, parts: at });
    }

    fn model(&self, kit: u32, part: usize) -> u64 {
        self.words[&self.records[&kit].parts[part]][0]
    }
}

impl Store for Memory {
    fn record(&mut self, kit: u32) -> Option<Record> {
        self.records.get(&kit).cloned()
    }
    fn words(&mut self, at: u64) -> Option<Words> {
        self.words.get(&at).copied()
    }
    fn write(&mut self, at: u64, words: Words) -> bool {
        self.words.insert(at, words).is_some()
    }
}

fn store() -> Memory {
    let mut memory = Memory::default();
    memory.kit(GRILL_KIT, 0, &[[MALE_GRILL_MODEL, MALE_SET, 3, 4]]);
    memory.kit(HAIR_KIT, 0, &[[MALE_HAIR, 1, 2, 3], [HIDDEN, 5, 6, 7]]);
    memory.kit(VARIANT_KIT, HAIR_KIT, &[]);
    memory.kit(PLAIN_KIT, 0, &[[0x1234, 1, 2, 3]]);
    memory.kit(LASH_KIT, 0, &[[LUCIA_LASHES, 1, 2, 3], [HIDDEN, 5, 6, 7]]);
    memory
}

#[test]
fn a_male_grill_on_the_female_body_gets_her_model_and_a_set_it_draws() {
    let mut memory = store();
    let mut fitter = Fitter::default();
    let done = fitter.wear(&mut memory, 1, Body::Female, &[GRILL_KIT]);
    assert_eq!(done.fitted, vec![GRILL_KIT]);
    let at = memory.records[&GRILL_KIT].parts[0];
    let words = memory.words[&at];
    assert_eq!(words[0], FEMALE_GRILL_MODEL);
    assert_eq!(words[1..], GOOD_GRILL_MATERIAL);
    fitter.release(&mut memory, 1);
    assert_eq!(
        memory.words[&at],
        [MALE_GRILL_MODEL, MALE_SET, 3, 4],
        "back"
    );
}

#[test]
fn a_style_of_the_body_itself_is_left_as_it_is() {
    let mut memory = store();
    let mut fitter = Fitter::default();
    let done = fitter.wear(
        &mut memory,
        1,
        Body::Male,
        &[GRILL_KIT, HAIR_KIT, PLAIN_KIT],
    );
    assert!(done.fitted.is_empty());
    assert_eq!(memory.model(HAIR_KIT, 0), MALE_HAIR);
}

#[test]
fn a_variant_is_fitted_through_its_base_kit_with_the_hidden_head_piece() {
    let mut memory = store();
    let mut fitter = Fitter::default();
    let done = fitter.wear(&mut memory, 1, Body::Female, &[VARIANT_KIT]);
    assert_eq!(done.fitted, vec![VARIANT_KIT]);
    assert_eq!(memory.model(HAIR_KIT, 0), FEMALE_HAIR);
    assert_ne!(
        memory.model(HAIR_KIT, 1),
        HIDDEN,
        "made for the other body: paired too"
    );
}

#[test]
fn the_hidden_head_piece_stays_on_a_kit_of_the_body_itself() {
    let mut memory = store();
    memory.kit(0x60, 0, &[[HIDDEN, 1, 2, 3], [0x1234, 1, 2, 3]]);
    let mut fitter = Fitter::default();
    fitter.wear(&mut memory, 1, Body::Female, &[0x60]);
    assert_eq!(memory.model(0x60, 0), HIDDEN);
    // Lucia's lashes on the male body: Jason's lashes stand in, the hidden piece follows.
    fitter.wear(&mut memory, 2, Body::Male, &[LASH_KIT]);
    assert_eq!(memory.model(LASH_KIT, 0), JASON_LASHES);
}

#[test]
fn a_kit_worn_by_the_other_body_is_held_until_they_let_go() {
    let mut memory = store();
    let mut fitter = Fitter::default();
    fitter.wear(&mut memory, 1, Body::Female, &[GRILL_KIT]);
    fitter.wear(&mut memory, 2, Body::Female, &[GRILL_KIT]);
    let done = fitter.wear(&mut memory, 3, Body::Male, &[GRILL_KIT]);
    assert_eq!(done.held, vec![GRILL_KIT]);
    fitter.release(&mut memory, 1);
    assert_eq!(
        memory.model(GRILL_KIT, 0),
        FEMALE_GRILL_MODEL,
        "2 still wears it"
    );
    fitter.release(&mut memory, 2);
    assert_eq!(memory.model(GRILL_KIT, 0), MALE_GRILL_MODEL);
    let done = fitter.wear(&mut memory, 3, Body::Male, &[GRILL_KIT]);
    assert!(done.held.is_empty());
    assert_eq!(fitter.people(), BTreeSet::from([3]));
}

#[test]
fn wearing_again_lets_go_of_what_was_worn_and_release_all_puts_everything_back() {
    let mut memory = store();
    let mut fitter = Fitter::default();
    fitter.wear(&mut memory, 1, Body::Female, &[GRILL_KIT]);
    fitter.wear(&mut memory, 1, Body::Female, &[HAIR_KIT]);
    assert_eq!(memory.model(GRILL_KIT, 0), MALE_GRILL_MODEL);
    assert_eq!(memory.model(HAIR_KIT, 0), FEMALE_HAIR);
    // A part the game changed since is not written over.
    let at = memory.records[&HAIR_KIT].parts[1];
    memory.words.insert(at, [9, 9, 9, 9]);
    fitter.release_all(&mut memory);
    assert_eq!(memory.model(HAIR_KIT, 0), MALE_HAIR);
    assert_eq!(memory.words[&at], [9, 9, 9, 9]);
    assert!(fitter.people().is_empty());
}
