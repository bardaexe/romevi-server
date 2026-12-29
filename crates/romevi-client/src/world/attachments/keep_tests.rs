// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Weapon attachments against a fake armoury: what goes on, what comes off, and when a key is
//! given up.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::PlayerId;

use super::keep::{ATTACHMENT_TRIES_MOST, Armoury, Attachments, CHECK_EVERY};

const RIFLE: u32 = 0x5DD5_E66D;
const PISTOL: u32 = 0x1234_5678;
const SUPPRESSOR: u32 = 0xA1;
const SCOPE: u32 = 0xA2;
/// A key the fake weapon never takes.
const ANOTHER_GUNS: u32 = 0xB1;
const GUN: u128 = 0xAAAA;
const DRAWN_AGAIN: u128 = 0xBBBB;

#[derive(Default)]
struct Fake {
    /// The weapon and object in each player's hand.
    hands: BTreeMap<PlayerId, (u32, u128)>,
    /// The keys on each object.
    on: BTreeMap<u128, BTreeSet<u32>>,
    /// The stand-ins here.
    bodies: BTreeMap<PlayerId, u128>,
    adds: Vec<(u128, Vec<u32>)>,
    removes: Vec<(u128, u32)>,
}

impl Armoury for Fake {
    fn held(&mut self, player: PlayerId) -> Option<(u32, u128)> {
        self.hands.get(&player).copied()
    }

    fn body(&self, player: PlayerId) -> Option<u128> {
        self.bodies.get(&player).copied()
    }

    fn is_on(&mut self, object: u128, key: u32) -> bool {
        self.on.get(&object).is_some_and(|keys| keys.contains(&key))
    }

    fn add(&mut self, object: u128, keys: &[u32]) {
        self.adds.push((object, keys.to_vec()));
        let on = self.on.entry(object).or_default();
        on.extend(keys.iter().filter(|key| **key != ANOTHER_GUNS));
    }

    fn remove(&mut self, object: u128, key: u32) {
        self.removes.push((object, key));
        self.on.entry(object).or_default().remove(&key);
    }
}

fn player() -> PlayerId {
    PlayerId::new(3)
}

/// `count` checks, each [`CHECK_EVERY`] after the last.
fn checks(kept: &mut Attachments, fake: &mut Fake, start: Instant, count: u32) {
    for step in 0..count {
        kept.frame(fake, start + CHECK_EVERY * step);
    }
}

#[test]
fn missing_keys_go_on_in_one_call_and_only_on_the_wanted_weapon() {
    let mut fake = Fake::default();
    fake.hands.insert(player(), (PISTOL, GUN));
    let mut kept = Attachments::default();
    kept.told(player(), RIFLE, vec![SUPPRESSOR, SCOPE]);
    let start = Instant::now();
    kept.frame(&mut fake, start);
    assert!(fake.adds.is_empty(), "another weapon in hand: nothing");

    fake.hands.insert(player(), (RIFLE, GUN));
    // Within the check's wait: nothing yet.
    kept.frame(&mut fake, start + CHECK_EVERY / 2);
    assert!(fake.adds.is_empty());
    kept.frame(&mut fake, start + CHECK_EVERY);
    assert_eq!(fake.adds, vec![(GUN, vec![SUPPRESSOR, SCOPE])]);
    // On already: not added again.
    kept.frame(&mut fake, start + CHECK_EVERY * 2);
    assert_eq!(fake.adds.len(), 1);
}

#[test]
fn a_part_the_game_dropped_or_a_new_object_gets_it_back() {
    let mut fake = Fake::default();
    fake.hands.insert(player(), (RIFLE, GUN));
    let mut kept = Attachments::default();
    kept.told(player(), RIFLE, vec![SUPPRESSOR]);
    let start = Instant::now();
    kept.frame(&mut fake, start);
    fake.on.clear();
    kept.frame(&mut fake, start + CHECK_EVERY);
    fake.hands.insert(player(), (RIFLE, DRAWN_AGAIN));
    kept.frame(&mut fake, start + CHECK_EVERY * 2);
    assert_eq!(
        fake.adds,
        vec![
            (GUN, vec![SUPPRESSOR]),
            (GUN, vec![SUPPRESSOR]),
            (DRAWN_AGAIN, vec![SUPPRESSOR])
        ]
    );
}

#[test]
fn keys_a_newer_list_drops_come_off_and_an_empty_list_is_then_forgotten() {
    let mut fake = Fake::default();
    fake.hands.insert(player(), (RIFLE, GUN));
    let mut kept = Attachments::default();
    kept.told(player(), RIFLE, vec![SUPPRESSOR, SCOPE]);
    let start = Instant::now();
    kept.frame(&mut fake, start);
    kept.told(player(), RIFLE, vec![SCOPE]);
    kept.frame(&mut fake, start + CHECK_EVERY);
    assert_eq!(fake.removes, vec![(GUN, SUPPRESSOR)]);
    kept.told(player(), RIFLE, Vec::new());
    kept.frame(&mut fake, start + CHECK_EVERY * 2);
    assert_eq!(fake.removes, vec![(GUN, SUPPRESSOR), (GUN, SCOPE)]);
    // Forgotten: a part put on by someone else stays.
    fake.on.entry(GUN).or_default().insert(SUPPRESSOR);
    kept.frame(&mut fake, start + CHECK_EVERY * 3);
    assert_eq!(fake.removes.len(), 2);
}

#[test]
fn a_key_the_weapon_does_not_take_is_given_up_after_its_tries() {
    let mut fake = Fake::default();
    fake.hands.insert(player(), (RIFLE, GUN));
    let mut kept = Attachments::default();
    kept.told(player(), RIFLE, vec![ANOTHER_GUNS]);
    checks(
        &mut kept,
        &mut fake,
        Instant::now(),
        ATTACHMENT_TRIES_MOST + 3,
    );
    assert_eq!(fake.adds.len(), ATTACHMENT_TRIES_MOST as usize);
}

#[test]
fn no_weapon_and_no_list_forgets_the_player_and_a_session_clears_all() {
    let mut fake = Fake::default();
    let mut kept = Attachments::default();
    kept.told(player(), RIFLE, vec![SUPPRESSOR]);
    kept.told(player(), 0, Vec::new());
    let start = Instant::now();
    kept.frame(&mut fake, start);
    fake.hands.insert(player(), (RIFLE, GUN));
    kept.frame(&mut fake, start + CHECK_EVERY);
    assert!(fake.adds.is_empty());

    kept.told(player(), RIFLE, vec![SUPPRESSOR]);
    kept.clear();
    kept.frame(&mut fake, start + CHECK_EVERY * 2);
    assert!(fake.adds.is_empty());
}

#[test]
fn somebody_else_in_the_player_s_place_has_them_in_the_same_frame() {
    let (mut fake, mut kept) = (Fake::default(), Attachments::default());
    fake.hands.insert(player(), (RIFLE, GUN));
    fake.bodies.insert(player(), 1);
    kept.told(player(), RIFLE, vec![SCOPE]);
    let start = Instant::now();
    kept.frame(&mut fake, start);
    kept.frame(&mut fake, start);
    assert_eq!(fake.adds.len(), 1);
    fake.hands.insert(player(), (RIFLE, DRAWN_AGAIN));
    fake.bodies.insert(player(), 2);
    kept.frame(&mut fake, start);
    assert_eq!(fake.adds.last(), Some(&(DRAWN_AGAIN, vec![SCOPE])));
}
