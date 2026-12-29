// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The fastenings against a fake scene: attached once both are here, attached again after a
//! copy was made again, let go when cleared (the stand-in handed back), and a new session.

use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::order::{Fastened, Fastening};

use super::keep::{CHECK_EVERY, Kept, Scene};

/// The players and the entity of the tests: a subject, a player target and a shared car.
const SUBJECT: u64 = 2;
const TARGET: u64 = 3;
const CAR: u64 = 1_048_577;

/// What the fake game has and was told.
#[derive(Debug, Default)]
struct Fake {
    here: BTreeMap<u64, u128>,
    attached: Vec<(u128, u128)>,
    attaches: Vec<(u128, u128)>,
    detaches: Vec<u128>,
}

impl Scene for Fake {
    fn entity(&self, id: u64) -> Option<u128> {
        self.here.get(&id).copied()
    }

    fn attached(&self, subject: u128, target: u128) -> bool {
        self.attached.contains(&(subject, target))
    }

    fn attach(&mut self, subject: u128, (target, _): (u128, u64), _: &Fastening) {
        self.attaches.push((subject, target));
        self.attached.retain(|(attached, _)| *attached != subject);
        self.attached.push((subject, target));
    }

    fn detach(&mut self, subject: u128) {
        self.detaches.push(subject);
        self.attached.retain(|(attached, _)| *attached != subject);
    }
}

fn to(target: u64) -> Fastened {
    Fastened {
        all: vec![Fastening {
            subject: SUBJECT,
            target,
            bone: 0,
            offset: [0.0, 0.5, 0.0],
            rotation: [0.0; 3],
            collision: false,
        }],
    }
}

fn cleared() -> Fastened {
    Fastened::default()
}

#[test]
fn attached_once_both_are_here_and_written_for_the_follower() {
    let now = Instant::now();
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    kept.told(&to(TARGET));
    fake.here.insert(SUBJECT, 0xA);
    assert_eq!(kept.frame(&mut fake, now), Some(Vec::new()));
    assert!(fake.attaches.is_empty());
    // Not checked again before its time.
    fake.here.insert(TARGET, 0xB);
    assert_eq!(kept.frame(&mut fake, now), None);
    let later = now + CHECK_EVERY;
    assert_eq!(kept.frame(&mut fake, later), Some(vec![SUBJECT]));
    assert_eq!(fake.attaches, [(0xA, 0xB)]);
    // Attached and the same: nothing more.
    kept.frame(&mut fake, later + CHECK_EVERY);
    assert_eq!(fake.attaches.len(), 1);
    // The same two at another offset: attached anew, without letting go in between.
    let mut moved = to(TARGET);
    moved.all[0].offset = [0.0, 0.8, 0.0];
    kept.told(&moved);
    kept.frame(&mut fake, later + CHECK_EVERY);
    assert_eq!((fake.attaches.len(), fake.detaches.len()), (2, 0));
}

#[test]
fn a_copy_made_again_is_attached_again_and_the_game_undoing_it_is_redone() {
    let now = Instant::now();
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    fake.here.extend([(SUBJECT, 0xA), (CAR, 0xC)]);
    kept.told(&to(CAR));
    kept.frame(&mut fake, now);
    fake.here.insert(CAR, 0xD);
    kept.frame(&mut fake, now + CHECK_EVERY);
    assert_eq!(fake.detaches, [0xA]);
    assert_eq!(fake.attaches, [(0xA, 0xC), (0xA, 0xD)]);
    // The game let go on its own: attached again at the next check.
    fake.attached.clear();
    kept.frame(&mut fake, now + CHECK_EVERY * 2);
    assert_eq!(fake.attaches.last(), Some(&(0xA, 0xD)));
}

#[test]
fn cleared_or_the_target_gone_lets_go_and_hands_the_stand_in_back() {
    let now = Instant::now();
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    fake.here.extend([(SUBJECT, 0xA), (TARGET, 0xB)]);
    kept.told(&to(TARGET));
    kept.frame(&mut fake, now);
    fake.here.remove(&TARGET);
    assert_eq!(kept.frame(&mut fake, now + CHECK_EVERY), Some(Vec::new()));
    assert_eq!(fake.detaches, [0xA]);
    fake.here.insert(TARGET, 0xB);
    kept.frame(&mut fake, now + CHECK_EVERY * 2);
    kept.told(&cleared());
    // Told: checked at once.
    assert_eq!(
        kept.frame(&mut fake, now + CHECK_EVERY * 2),
        Some(Vec::new())
    );
    assert_eq!(fake.detaches, [0xA, 0xA]);
}

#[test]
fn a_new_session_lets_go_of_everything() {
    let now = Instant::now();
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    fake.here.extend([(SUBJECT, 0xA), (TARGET, 0xB)]);
    kept.told(&to(TARGET));
    kept.frame(&mut fake, now);
    kept.forget();
    kept.frame(&mut fake, now);
    assert_eq!(fake.detaches, [0xA]);
    assert!(fake.attached.is_empty());
}

#[test]
fn another_server_lets_go_at_once_and_keeps_nothing() {
    let now = Instant::now();
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    fake.here.extend([(SUBJECT, 0xA), (CAR, 0xC)]);
    kept.told(&to(CAR));
    kept.frame(&mut fake, now);
    assert!(kept.holds());
    // Without a frame in the world in between: a switch runs none.
    kept.leave(&mut fake);
    assert_eq!(fake.detaches, [0xA]);
    assert!(!kept.holds());
    kept.frame(&mut fake, now + CHECK_EVERY);
    assert_eq!((fake.attaches.len(), fake.detaches.len()), (1, 1));
}

#[test]
fn somebody_else_in_the_place_of_either_is_fastened_in_the_same_frame() {
    let now = Instant::now();
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    fake.here.extend([(SUBJECT, 0xA), (CAR, 0xC)]);
    kept.told(&to(CAR));
    kept.frame(&mut fake, now);
    assert_eq!(kept.frame(&mut fake, now), None);
    fake.here.insert(SUBJECT, 0xB);
    assert_eq!(kept.frame(&mut fake, now), Some(vec![SUBJECT]));
    fake.here.insert(CAR, 0xD);
    kept.frame(&mut fake, now);
    assert_eq!(fake.attaches, [(0xA, 0xC), (0xB, 0xC), (0xB, 0xD)]);
    assert_eq!(kept.frame(&mut fake, now), None);
}
