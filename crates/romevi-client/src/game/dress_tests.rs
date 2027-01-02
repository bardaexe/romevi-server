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
    /// Pieces the game cannot be asked about.
    unreadable: BTreeSet<u32>,
    /// The `may_go` of each strip.
    may_go: Vec<Option<Vec<u32>>>,
    /// Pieces a strip leaves on.
    stuck: BTreeSet<u32>,
    /// The colours the game has of a piece, besides its normal one.
    colours: BTreeMap<u32, Vec<u32>>,
    /// The colour each piece was asked in (none: its normal one).
    asked: Vec<(u32, Option<u32>)>,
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
    fn strip(&mut self, ped: Guid, may_go: Option<&[u32]>) -> Result<Stripped, String> {
        self.stripped.push(ped);
        self.may_go.push(may_go.map(<[u32]>::to_vec));
        let stuck = &self.stuck;
        self.worn.retain(|&(of, item)| {
            of != ped || stuck.contains(&item) || may_go.is_some_and(|ok| !ok.contains(&item))
        });
        Ok(Stripped { off: 3, kept: 0 })
    }
    fn put_on(&mut self, ped: Guid, item: u32, variant: Option<u32>) -> Option<PutOn> {
        if !self.peds.contains_key(&ped) {
            return None;
        }
        if self.unknown.contains(&item) {
            return Some(PutOn::Refused);
        }
        self.put.push((ped, item));
        self.asked.push((item, variant));
        if !self.lost.contains(&item) {
            self.worn.insert((ped, item));
        }
        let had = variant.is_none_or(|key| {
            self.colours
                .get(&item)
                .is_some_and(|keys| keys.contains(&key))
        });
        Some(if had { PutOn::Asked } else { PutOn::Plain })
    }
    fn wearing(&mut self, ped: Guid, item: u32) -> Option<bool> {
        if self.unreadable.contains(&item) {
            return None;
        }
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
fn a_look_without_pieces_leaves_the_model_s_own_clothes_on() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.peds.insert(PED, MODEL);
    dresser.dress(PED, MODEL, &[], Source::Preview);
    let ended = run(&mut dresser, &mut game, LANDING_TICKS * 2);
    assert!(ended[0].1.done && ended[0].1.missing.is_empty());
    assert!(game.stripped.is_empty() && game.put.is_empty());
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
                missing: vec![],
                plain: vec![],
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
            missing: vec![],
            plain: vec![],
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
                missing: vec![2, 3],
                plain: vec![],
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
                missing: vec![1, 2],
                plain: vec![],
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
                missing: vec![],
                plain: vec![],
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

/// Steps until something finishes: the frames it took and what finished.
fn frames_to_finish(dresser: &mut Dresser, game: &mut Fake) -> (u64, Vec<(Guid, Dressed)>) {
    for frame in 1..=LANDING_TICKS * 2 {
        let ended = dresser.step(game);
        if !ended.is_empty() {
            return (frame, ended);
        }
    }
    (u64::MAX, Vec::new())
}

#[test]
fn a_piece_the_game_cannot_be_asked_about_is_missing_but_not_waited_for() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.unreadable.insert(2);
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Preview);
    let (frames, ended) = frames_to_finish(&mut dresser, &mut game);
    assert_eq!(
        ended,
        vec![(
            PED,
            Dressed {
                done: true,
                missing: vec![2],
                plain: vec![],
            }
        )]
    );
    assert!(frames < LANDING_TICKS, "done in {frames} frames");
}

#[test]
fn a_change_takes_off_and_puts_on_only_its_pieces_then_reads_back_the_whole_look() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Preview);
    run(&mut dresser, &mut game, 400);
    game.put.clear();
    let change = Change {
        may_go: vec![2],
        put: vec![4],
        gone: vec![2],
    };
    dresser.change(PED, MODEL, &[1, 3, 4], &change, Source::Preview);
    let (_, ended) = frames_to_finish(&mut dresser, &mut game);
    assert_eq!(
        ended,
        vec![(
            PED,
            Dressed {
                done: true,
                missing: vec![],
                plain: vec![],
            }
        )]
    );
    assert_eq!(game.put, vec![(PED, 4)], "only the new piece goes on");
    assert_eq!(game.may_go.last(), Some(&Some(vec![2])));
    assert!(game.worn.contains(&(PED, 1)) && !game.worn.contains(&(PED, 2)));
}

#[test]
fn a_change_on_the_player_s_own_ped_goes_on_as_theirs_and_never_as_a_preview() {
    let change = Change {
        may_go: vec![2],
        put: vec![4],
        gone: vec![2],
    };
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(ME, MODEL, &[1, 2], Source::Own);
    run(&mut dresser, &mut game, 400);
    dresser.change(ME, MODEL, &[1, 4], &change, Source::Own);
    let (_, ended) = frames_to_finish(&mut dresser, &mut game);
    assert!(ended[0].1.done && ended[0].1.missing.is_empty());
    assert!(game.worn.contains(&(ME, 4)) && !game.worn.contains(&(ME, 2)));
    // The player's ped as a preview person's: the queue puts nothing on it.
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(ME, MODEL, &[1, 2], Source::Own);
    run(&mut dresser, &mut game, 400);
    dresser.change(ME, MODEL, &[1, 4], &change, Source::Preview);
    let (_, ended) = frames_to_finish(&mut dresser, &mut game);
    assert!(!ended[0].1.done);
    assert!(!game.worn.contains(&(ME, 4)));
}

#[test]
fn a_change_whose_piece_stays_on_is_not_done() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(PED, MODEL, &[1, 2], Source::Preview);
    run(&mut dresser, &mut game, 400);
    game.stuck.insert(2);
    let change = Change {
        may_go: vec![2],
        put: vec![],
        gone: vec![2],
    };
    dresser.change(PED, MODEL, &[1], &change, Source::Preview);
    let (_, ended) = frames_to_finish(&mut dresser, &mut game);
    assert_eq!(ended.len(), 1);
    assert!(!ended[0].1.done);
}

#[test]
fn a_change_that_takes_nothing_off_strips_nothing() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    dresser.dress(PED, MODEL, &[1], Source::Preview);
    run(&mut dresser, &mut game, 400);
    let change = Change {
        may_go: vec![],
        put: vec![5],
        gone: vec![],
    };
    dresser.change(PED, MODEL, &[1, 5], &change, Source::Preview);
    let (_, ended) = frames_to_finish(&mut dresser, &mut game);
    assert!(ended[0].1.done && ended[0].1.missing.is_empty());
    assert_eq!(game.stripped.len(), 1, "only the first dressing stripped");
}

#[test]
fn a_piece_goes_on_in_its_colour_or_is_told_in_its_normal_one() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.colours.insert(2, vec![0x55]);
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Preview);
    dresser.colour(PED, &[(2, 0x55), (3, 0x66)]);
    let ended = run(&mut dresser, &mut game, 400);
    let dressed = Dressed {
        done: true,
        missing: vec![],
        plain: vec![3],
    };
    assert_eq!(ended, vec![(PED, dressed.clone())]);
    assert_eq!(
        game.asked,
        vec![(1, None), (2, Some(0x55)), (3, Some(0x66))]
    );
    assert_eq!(dressed.told(), vec![3], "told back as missing");
    dresser.forget(PED);
    game.asked.clear();
    dresser.dress(PED, MODEL, &[2], Source::Preview);
    run(&mut dresser, &mut game, 400);
    assert_eq!(
        game.asked,
        vec![(2, None)],
        "a forgotten ped's colours go with it"
    );
}

#[test]
fn a_person_to_be_photographed_is_dressed_at_once_and_not_kept_waiting_for_a_lost_piece() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    let pieces = long_look();
    let last = pieces.len() as u32;
    game.lost.insert(last);
    dresser.dress(PED, MODEL, &pieces, Source::Portrait);
    dresser.dress(ME, MODEL, &[107, 108], Source::Own);
    dresser.step(&mut game);
    let of = |ped: Guid, game: &Fake| game.put.iter().filter(|(of, _)| *of == ped).count();
    assert_eq!(of(PED, &game), UNSEEN_PIECES, "many pieces in one frame");
    assert_eq!(of(ME, &game), 1, "this player's own pace is as ever");
    let (mut frames, mut ended) = (0, Vec::new());
    while ended.iter().all(|(ped, _)| *ped != PED) && frames < LANDING_TICKS {
        ended.extend(dresser.step(&mut game));
        frames += 1;
    }
    assert!((QUIET..LANDING_TICKS).contains(&frames), "{frames}");
    let (_, dressed) = ended.iter().find(|(ped, _)| *ped == PED).unwrap();
    assert!(dressed.done);
    assert_eq!(dressed.missing, [last]);
}

#[test]
fn a_person_nobody_sees_yet_starts_over_once_when_a_first_piece_is_not_on() {
    for source in [Source::Portrait, Source::Successor] {
        let (mut dresser, mut game) = (Dresser::default(), Fake::new());
        game.lost.insert(2);
        dresser.dress(PED, MODEL, &[1, 2, 3], source);
        assert!(run(&mut dresser, &mut game, LANDING_TICKS * 3 / 2).is_empty());
        assert_eq!(game.stripped.len(), 2, "the clothes came off again");
        game.worn.insert((PED, 2));
        let ended = run(&mut dresser, &mut game, LANDING_TICKS);
        assert!(ended[0].1.done && ended[0].1.missing.is_empty());
    }
}

#[test]
fn a_person_nobody_sees_yet_starts_over_only_once() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.lost.insert(2);
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Successor);
    let ended = run(&mut dresser, &mut game, LANDING_TICKS * 8);
    assert_eq!(ended[0].1.missing, [2]);
    assert_eq!(game.stripped.len(), 2);
}

#[test]
fn a_person_whose_pieces_still_arrive_is_waited_for() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.lost.extend([1, 2, 3]);
    dresser.dress(PED, MODEL, &[1, 2, 3], Source::Other);
    for piece in 1..=3 {
        assert!(run(&mut dresser, &mut game, LANDING_TICKS * 3 / 4).is_empty());
        game.worn.insert((PED, piece));
    }
    let ended = run(&mut dresser, &mut game, LANDING_TICKS);
    assert!(ended[0].1.missing.is_empty());
}

/// The pieces of a look too long to go on in one go.
fn long_look() -> Vec<u32> {
    (1..=FIRST_PIECES as u32 + 5).collect()
}

/// The pieces asked for once `frames` more have passed.
fn asked_after(dresser: &mut Dresser, game: &mut Fake, frames: u64) -> usize {
    for _ in 0..frames {
        dresser.step(game);
    }
    game.put.len()
}

#[test]
fn the_rest_of_a_long_look_waits_until_its_first_pieces_are_on() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    let look = long_look();
    game.lost.insert(4);
    dresser.dress(PED, MODEL, &look, Source::Successor);
    assert_eq!(
        asked_after(&mut dresser, &mut game, LANDING_TICKS / 2),
        FIRST_PIECES,
        "the fourth is still on its way"
    );
    game.worn.insert((PED, 4));
    let (_, ended) = frames_to_finish(&mut dresser, &mut game);
    assert!(ended[0].1.missing.is_empty());
    let put: Vec<u32> = game.put.iter().map(|&(_, piece)| piece).collect();
    assert_eq!(put, look, "each asked for once, in order");
}

#[test]
fn a_first_piece_that_never_shows_holds_the_rest_up_for_a_while_only() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.lost.insert(4);
    dresser.dress(PED, MODEL, &long_look(), Source::Other);
    let ended = run(&mut dresser, &mut game, LANDING_TICKS * 8);
    assert_eq!(ended[0].1.missing, [4]);
    assert_eq!(game.put.len(), long_look().len());
}

#[test]
fn first_pieces_of_which_none_came_on_are_asked_for_once_more() {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.lost.extend(long_look());
    dresser.dress(PED, MODEL, &long_look(), Source::Other);
    run(&mut dresser, &mut game, LANDING_TICKS * 8);
    assert_eq!(game.put.len(), FIRST_PIECES + long_look().len());
}

/// The frames a look of `pieces` takes when the game never shows `lost`, and what it came to.
fn dressed_without(lost: &[u32], pieces: &[u32], source: Source) -> (u64, Dressed) {
    let (mut dresser, mut game) = (Dresser::default(), Fake::new());
    game.lost.extend(lost);
    dresser.dress(PED, MODEL, pieces, source);
    for frame in 1..=LANDING_TICKS * 8 {
        if let Some((_, dressed)) = dresser.step(&mut game).pop() {
            return (frame, dressed);
        }
    }
    panic!("never dressed");
}

#[test]
fn pieces_past_the_game_s_limit_hold_nobody_up() {
    let look = long_look();
    let last = [look.len() as u32 - 1, look.len() as u32];
    for source in [Source::Other, Source::Preview, Source::Successor] {
        let (whole, _) = dressed_without(&[], &look, source);
        let (frames, dressed) = dressed_without(&last, &look, source);
        assert!(dressed.done);
        assert_eq!(dressed.missing, last);
        assert!(
            frames <= whole + QUIET + CHECK_EVERY,
            "{source:?}: {frames} frames, {whole} with every piece"
        );
    }
}

#[test]
fn a_person_made_out_of_sight_takes_the_place_of_one_soon() {
    let look = long_look();
    let (frames, _) = dressed_without(&[look.len() as u32], &look, Source::Successor);
    assert!(frames < LANDING_TICKS, "{frames}");
}

#[test]
fn a_missing_piece_of_a_short_look_is_waited_for() {
    let (frames, dressed) = dressed_without(&[3], &[1, 2, 3], Source::Preview);
    assert!(frames >= LANDING_TICKS, "{frames}");
    assert_eq!(dressed.missing, [3]);
}
