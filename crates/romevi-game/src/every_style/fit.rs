// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! Fitting a style to the body that wears it. A kit's record in the kit store lists its parts,
//! each with four words: its 3D model, its material set and two more. Where a part's model is made
//! for the other body and the same model exists for this one ([`super::kits::pair_for`]), the part
//! is pointed at it while a person of this body wears the kit; a grill drawn with a material set
//! its model cannot draw gets one that both grill models draw.
//!
//! `fit_kit` is ExtendedShops' `fit_kit` (`src/fit/body_fit.cpp`) without its converted files:
//! a kit and its base kits (up to four deep), at most 16 parts each, the hidden head piece paired
//! only on kits made for the other body, and the grill's material sets. The kit store is one for
//! the whole game, so a kit is fitted for one body at a time: [`Fitter`] keeps who wears each kit,
//! and a kit worn by a person of the other body is left as it is until they no longer wear it.

use std::collections::{BTreeMap, BTreeSet};

use super::kits::{Body, pair_for};

/// A person, by the 16-byte value the game names them with.
pub type Person = u128;

/// The four words of a part: model, material set and two more.
pub type Words = [u64; 4];

/// A kit's record, as fitting reads it: its base kit (0 for none) and where each part's words are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub base: u32,
    pub parts: Vec<u64>,
}

/// The kit store, as fitting reaches it.
pub trait Store {
    fn record(&mut self, kit: u32) -> Option<Record>;
    fn words(&mut self, at: u64) -> Option<Words>;
    fn write(&mut self, at: u64, words: Words) -> bool;
}

/// How deep a kit's base kits are followed.
const MOST_DEPTH: usize = 4;
/// The most parts of one record looked at.
const MOST_PARTS: usize = 16;

/// The hidden head pieces of the two bodies: paired only on a kit made for the other body.
const HIDDEN_HEAD: [u64; 2] = [0x1A49_A1C5_BB7D_A0A2, 0xF1F9_72A2_338A_2A96];
/// The female and the male grill model (`teethaccsgrills_fr1_001`, `teethaccsgrills_mr1_001`).
const FEMALE_GRILL: u64 = 0x9B29_D574_E588_E437;
const MALE_GRILL: u64 = 0x2767_914A_D41E_AA07;
/// The material sets each grill model is drawn with by the game's own kits; another draws black.
const FEMALE_GRILL_SETS: [u64; 3] = [
    0xDB74_B933_26BE_AF3F,
    0x6EB9_DCFF_A44D_73E3,
    0xD228_8F45_8AC8_C7E2,
];
const MALE_GRILL_SETS: [u64; 2] = [0x010B_EF70_1CBA_F3B7, 0xD228_8F45_8AC8_C7E2];
/// A material set both grill models draw right (the male shop grill's), its three words.
const GOOD_GRILL_MATERIAL: [u64; 3] = [
    0xD228_8F45_8AC8_C7E2,
    0x13B3_A5B9_16AC_7F30,
    0x8DC9_0D48_0524_5ED9,
];

fn is_grill(model: u64) -> bool {
    model == FEMALE_GRILL || model == MALE_GRILL
}

/// Whether `model` draws right with material set `material`.
fn set_works(model: u64, material: u64) -> bool {
    match model {
        FEMALE_GRILL => FEMALE_GRILL_SETS.contains(&material),
        MALE_GRILL => MALE_GRILL_SETS.contains(&material),
        _ => true,
    }
}

fn own_grill(body: Body) -> u64 {
    match body {
        Body::Female => FEMALE_GRILL,
        Body::Male => MALE_GRILL,
    }
}

/// One part pointed elsewhere: where, what it was and what it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Patch {
    at: u64,
    old: Words,
    mine: Words,
}

/// What a part of a kit becomes for `body`, or `None` when it stays.
fn fitted(words: Words, body: Body, other_body: bool) -> Option<Words> {
    let pair = pair_for(words[0], body).filter(|_| other_body || !HIDDEN_HEAD.contains(&words[0]));
    let recolour = pair.is_none() && words[0] == own_grill(body) && !set_works(words[0], words[1]);
    if pair.is_none() && !recolour {
        return None;
    }
    let mut new = [pair.unwrap_or(words[0]), words[1], words[2], words[3]];
    if is_grill(new[0]) && !set_works(new[0], new[1]) {
        new[1..].copy_from_slice(&GOOD_GRILL_MATERIAL);
    }
    (new != words).then_some(new)
}

/// Points `kit`'s parts, and its base kits', at `body`'s models: the parts changed.
fn fit_kit(store: &mut impl Store, kit: u32, body: Body) -> Vec<Patch> {
    let mut patches = Vec::new();
    let mut next = kit;
    for _ in 0..MOST_DEPTH {
        let Some(record) = store.record(next) else {
            break;
        };
        let parts: Vec<(u64, Words)> = record
            .parts
            .iter()
            .take(MOST_PARTS)
            .map_while(|&at| store.words(at).map(|words| (at, words)))
            .collect();
        let other_body = parts.iter().any(|(_, words)| {
            words[0] != 0 && !HIDDEN_HEAD.contains(&words[0]) && pair_for(words[0], body).is_some()
        });
        for (at, words) in parts {
            if let Some(mine) = fitted(words, body, other_body)
                && store.write(at, mine)
            {
                patches.push(Patch {
                    at,
                    old: words,
                    mine,
                });
            }
        }
        next = record.base;
        if next == 0 {
            break;
        }
    }
    patches
}

/// A kit someone wears: the body it is fitted for, who wears it and what was changed for them.
#[derive(Clone, Debug)]
struct Worn {
    body: Body,
    people: BTreeSet<Person>,
    patches: Vec<Patch>,
}

/// Who wears which kit, and the kit store's parts pointed elsewhere for them.
#[derive(Debug, Default)]
pub struct Fitter {
    worn: BTreeMap<u32, Worn>,
}

/// What [`Fitter::wear`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fitted {
    /// Kits whose parts were pointed at this body's models.
    pub fitted: Vec<u32>,
    /// Kits worn by a person of the other body now: left as they are.
    pub held: Vec<u32>,
}

impl Fitter {
    /// `person`, of `body`, wears `kits` now (and nothing they wore before): each is fitted to
    /// the body, unless a person of the other body wears it.
    pub fn wear(
        &mut self,
        store: &mut impl Store,
        person: Person,
        body: Body,
        kits: &[u32],
    ) -> Fitted {
        self.release(store, person);
        let mut out = Fitted::default();
        for &kit in kits {
            match self.worn.get_mut(&kit) {
                Some(worn) if worn.body == body => {
                    worn.people.insert(person);
                }
                Some(_) => out.held.push(kit),
                None => {
                    let patches = fit_kit(store, kit, body);
                    if !patches.is_empty() {
                        out.fitted.push(kit);
                    }
                    self.worn.insert(
                        kit,
                        Worn {
                            body,
                            people: BTreeSet::from([person]),
                            patches,
                        },
                    );
                }
            }
        }
        out
    }

    /// `person` wears none of the kits any more: a kit nobody wears gets its parts back.
    pub fn release(&mut self, store: &mut impl Store, person: Person) {
        let mut free = Vec::new();
        for (&kit, worn) in &mut self.worn {
            if worn.people.remove(&person) && worn.people.is_empty() {
                free.push(kit);
            }
        }
        for kit in free {
            if let Some(worn) = self.worn.remove(&kit) {
                undo(store, &worn.patches);
            }
        }
    }

    /// Everyone lets go: every part back as the game had it.
    pub fn release_all(&mut self, store: &mut impl Store) {
        for worn in std::mem::take(&mut self.worn).into_values() {
            undo(store, &worn.patches);
        }
    }

    /// The people who wear something.
    pub fn people(&self) -> BTreeSet<Person> {
        self.worn
            .values()
            .flat_map(|worn| worn.people.iter().copied())
            .collect()
    }
}

/// Parts back as they were, the last changed first, where they still hold what was written.
fn undo(store: &mut impl Store, patches: &[Patch]) {
    for patch in patches.iter().rev() {
        if store.words(patch.at) == Some(patch.mine) {
            store.write(patch.at, patch.old);
        }
    }
}

#[cfg(test)]
#[path = "fit_tests.rs"]
mod tests;
