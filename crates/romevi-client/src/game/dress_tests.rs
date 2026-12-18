// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::{BTreeMap, BTreeSet};

use super::*;

const MODEL: u64 = 0xF696_E2E6_6386_F821;
const PED: Guid = 0x1_0000_0000_0000_0001;
const ME: Guid = 0x2_0000_0000_0000_0001;

/// A game that wears what is put on after `lag` frames, refuses `unknown` and has `peds`.
#[derive(Default)]
struct Fake {
    supported: bool,
    peds: BTreeMap<Guid, u64>,
    unknown: BTreeSet<u32>,
    stripped: Vec<Guid>,
    put: Vec<(Guid, u32)>,
    worn: BTreeSet<(Guid, u32)>,
    /// Pieces put on that never show.
    lost: BTreeSet<u32>,
}

impl Fake {
    fn new() -> Self {
        Self {
            supported: true,
            peds: BTreeMap::from([(PED, MODEL), (ME, MODEL)]),
            ..Self::default()
        }
    }
}

impl Wardrobe for Fake {
    fn supported(&mut self) -> bool {
        self.supported
    }
    fn local(&mut self) -> Option<Guid> {
        Some(ME)
    }
    fn live(&mut self, ped: Guid) -> bool {
        self.peds.contains_key(&ped)
    }
    fn dead(&mut self, _: Guid) -> bool {
        false
    }
    fn model(&mut self, ped: Guid) -> Option<u64> {
        self.peds.get(&ped).copied()
    }
    fn strip(&mut self, ped: Guid) -> Result<Stripped, String> {
        self.stripped.push(ped);
        Ok(Stripped { off: 3, kept: 0 })
    }
    fn put_on(&mut self, ped: Guid, item: u32) -> Option<PutOn> {
        if !self.peds.contains_key(&ped) {
            return None;
        }
        if self.unknown.contains(&item) {
            return Some(PutOn::Refused);
        }
        self.put.push((ped, item));
        if !self.lost.contains(&item) {
            self.worn.insert((ped, item));
        }
        Some(PutOn::Asked)
    }
    fn wearing(&mut self, ped: Guid, item: u32) -> Option<bool> {
        Some(self.worn.contains(&(ped, item)))
    }
}

/// Steps until something finishes (at most `frames`).
fn run(dresser: &mut Dresser, game: &mut Fake, frames: u64) -> Vec<(Guid, Dressed)> {
    for _ in 0..frames {
        let ended = dresser.step(game);
        if !ended.is_empty() {
            return ended;
        }
    }
    Vec::new()
}

#[test]
fn a_ped_is_stripped_then_dressed_one_piece_at_a_time_and_told_done() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(PED, MODEL, &[1, 2, 3, 2], Source::Preview);
    assert!(dresser.busy(PED));
    dresser.step(&mut game);
    assert_eq!(game.stripped, vec![PED], "clothes off first, once");
    assert_eq!(game.put.len(), 1, "one piece a frame");
    let ended = run(&mut dresser, &mut game, 200);
    assert_eq!(
        ended,
        vec![(
            PED,
            Dressed {
                done: true,
                missing: vec![]
            }
        )]
    );
    assert_eq!(
        game.put,
        vec![(PED, 1), (PED, 2), (PED, 3)],
        "a piece twice goes on once"
    );
    assert_eq!(game.stripped.len(), 1);
    assert_eq!(
        dresser.take(PED),
        Some(Dressed {
            done: true,
            missing: vec![]
        })
    );
    assert_eq!(dresser.take(PED), None, "taken once");
    assert!(!dresser.busy(PED));
}

#[test]
fn refused_and_lost_pieces_are_missing() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.unknown.insert(2);
    game.lost.insert(3);
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Preview);
    let ended = run(&mut dresser, &mut game, 400);
    assert_eq!(
        ended,
        vec![(
            PED,
            Dressed {
                done: true,
                missing: vec![2, 3]
            }
        )]
    );
}

#[test]
fn a_ped_that_goes_is_not_dressed() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Preview);
    dresser.step(&mut game);
    game.peds.remove(&PED);
    let ended = run(&mut dresser, &mut game, 200);
    assert_eq!(ended.len(), 1);
    assert!(!ended[0].1.done);
}

#[test]
fn another_build_dresses_nobody_and_says_every_piece_is_missing() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.supported = false;
    dresser.dress(PED, MODEL, &[1, 2], Source::Preview);
    let ended = dresser.step(&mut game);
    assert_eq!(
        ended,
        vec![(
            PED,
            Dressed {
                done: true,
                missing: vec![1, 2]
            }
        )]
    );
    assert!(game.put.is_empty() && game.stripped.is_empty());
}

#[test]
fn a_new_look_replaces_the_one_being_put_on() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(ME, MODEL, &[1, 2, 3], Source::Own);
    dresser.step(&mut game);
    dresser.dress(ME, MODEL, &[7, 8], Source::Own);
    let ended = run(&mut dresser, &mut game, 200);
    assert_eq!(
        ended,
        vec![(
            ME,
            Dressed {
                done: true,
                missing: vec![]
            }
        )]
    );
    assert_eq!(game.put, vec![(ME, 1), (ME, 7), (ME, 8)]);
    assert_eq!(game.stripped, vec![ME, ME], "each look starts bare");
}

#[test]
fn another_players_look_never_dresses_this_player() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(ME, MODEL, &[1], Source::Other);
    let ended = run(&mut dresser, &mut game, 50);
    assert_eq!(ended.len(), 1);
    assert!(!ended[0].1.done);
    assert!(game.put.is_empty());
}

#[test]
fn peds_share_the_pacing() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(PED, MODEL, &[1, 2], Source::Preview);
    dresser.dress(ME, MODEL, &[5, 6], Source::Own);
    for _ in 0..4 {
        dresser.step(&mut game);
    }
    // One piece a frame, whichever ped; never two on one ped in a row.
    assert_eq!(game.put, vec![(PED, 1), (ME, 5)]);
}
