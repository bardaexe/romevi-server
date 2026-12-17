// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! Bringing styles in, against a kit store in memory.

use super::*;

/// Two styles the female street person's outfit brings, one another's brings, and a piece no
/// outfit brings (a head).
const FEMALE_STYLE: u32 = 0x0005_4C06;
const FEMALE_STYLE_TWO: u32 = 0x0012_8E05;
const OTHER_STYLE: u32 = 0x0109_C10B;
const HEAD: u32 = 0x0000_0001;
const FEMALE_MODEL: u64 = 0xF78B_B15D_0A04_C78B;
const OTHER_MODEL: u64 = 0xBC9F_F63E_CE77_DB3C;
const BODY: u64 = 0xF696_E2E6_6386_F821;

#[derive(Default)]
struct Game {
    present: BTreeSet<u32>,
    asked: Vec<u64>,
    released: Vec<Request>,
    gone: BTreeSet<Guid>,
    /// Models whose outfit the game does not take.
    refuses: BTreeSet<u64>,
}

impl Kits for Game {
    fn in_store(&mut self, kit: u32) -> Option<bool> {
        Some(self.present.contains(&kit))
    }
    fn request(&mut self, model: u64) -> Option<Request> {
        self.asked.push(model);
        (!self.refuses.contains(&model)).then_some(Request {
            low: model,
            high: 1,
        })
    }
    fn release(&mut self, request: Request) {
        self.released.push(request);
    }
    fn live(&mut self, ped: Guid) -> bool {
        !self.gone.contains(&ped)
    }
}

fn run(bringer: &mut Bringer, game: &mut Game, frames: u64) -> Vec<Ready> {
    let mut out = Vec::new();
    for _ in 0..frames {
        out.extend(bringer.step(game));
    }
    out
}

#[test]
fn a_look_whose_styles_are_in_goes_on_at_once() {
    let mut bringer = Bringer::default();
    let mut game = Game::default();
    game.present.insert(FEMALE_STYLE);
    bringer.dress(1, BODY, &[HEAD, FEMALE_STYLE], Source::Preview);
    assert!(bringer.waiting(1));
    let ready = bringer.step(&mut game);
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].pieces, vec![HEAD, FEMALE_STYLE]);
    assert!(game.asked.is_empty());
    assert!(!bringer.waiting(1));
}

#[test]
fn a_missing_style_has_its_street_person_s_outfit_asked_for_once() {
    let mut bringer = Bringer::default();
    let mut game = Game::default();
    bringer.dress(
        1,
        BODY,
        &[FEMALE_STYLE, FEMALE_STYLE_TWO, OTHER_STYLE],
        Source::Own,
    );
    assert!(run(&mut bringer, &mut game, CHECK_EVERY * 4).is_empty());
    let asked: BTreeSet<u64> = game.asked.iter().copied().collect();
    assert_eq!(game.asked.len(), 2, "one ask a model");
    assert_eq!(asked, BTreeSet::from([FEMALE_MODEL, OTHER_MODEL]));
    game.present
        .extend([FEMALE_STYLE, FEMALE_STYLE_TWO, OTHER_STYLE]);
    let ready = run(&mut bringer, &mut game, CHECK_EVERY);
    assert_eq!(ready.len(), 1);
    assert_eq!(bringer.held(), 2);
}

#[test]
fn a_look_goes_on_with_what_is_there_after_the_wait() {
    let mut bringer = Bringer::default();
    let mut game = Game::default();
    game.refuses.insert(OTHER_MODEL);
    bringer.dress(1, BODY, &[OTHER_STYLE], Source::Other);
    let ready = run(&mut bringer, &mut game, WAIT_MOST - 1);
    assert!(ready.is_empty());
    let ready = run(&mut bringer, &mut game, CHECK_EVERY);
    assert_eq!(ready.len(), 1, "given up waiting");
    assert_eq!(
        game.asked,
        vec![OTHER_MODEL],
        "not asked again within 30 seconds"
    );
}

#[test]
fn an_outfit_nobody_needs_is_given_back_after_a_while_and_a_needed_one_is_kept() {
    let mut bringer = Bringer::default();
    let mut game = Game::default();
    bringer.dress(1, BODY, &[FEMALE_STYLE], Source::Own);
    bringer.dress(2, BODY, &[OTHER_STYLE], Source::Other);
    run(&mut bringer, &mut game, CHECK_EVERY);
    game.present.extend([FEMALE_STYLE, OTHER_STYLE]);
    run(&mut bringer, &mut game, CHECK_EVERY);
    assert_eq!(bringer.held(), 2);
    // Person 2 leaves the game; person 1 keeps wearing theirs.
    game.gone.insert(2);
    run(&mut bringer, &mut game, KEEP_IDLE + PEOPLE_EVERY * 2);
    assert_eq!(
        game.released,
        vec![Request {
            low: OTHER_MODEL,
            high: 1
        }]
    );
    assert_eq!(bringer.held(), 1);
    // Dressed in something else: the other outfit goes too, in time.
    bringer.forget(1);
    run(&mut bringer, &mut game, KEEP_IDLE + PEOPLE_EVERY * 2);
    assert_eq!(bringer.held(), 0);
}

#[test]
fn clearing_gives_every_outfit_back_at_the_next_step() {
    let mut bringer = Bringer::default();
    let mut game = Game::default();
    bringer.dress(1, BODY, &[FEMALE_STYLE], Source::Own);
    run(&mut bringer, &mut game, 1);
    assert_eq!(bringer.held(), 1);
    bringer.clear();
    assert!(!bringer.waiting(1));
    run(&mut bringer, &mut game, 1);
    assert_eq!(game.released.len(), 1);
    assert_eq!(bringer.held(), 0);
}
