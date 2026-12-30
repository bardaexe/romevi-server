// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::platform::launcher::{SwitchTo, SwitchWay};

use super::machine::{Fact, Progress, Stage, Steps, Walk, Why};

/// A game and a server that answer each stage's fact as told; a stage not listed is done at once.
#[derive(Default)]
struct Fake {
    facts: BTreeMap<Stage, Fact>,
    begun: Vec<Stage>,
    told: Vec<&'static str>,
}

impl Steps for Fake {
    fn begin(&mut self, stage: Stage, _to: &SwitchTo) {
        self.begun.push(stage);
    }

    fn fact(&mut self, stage: Stage) -> Fact {
        self.facts.get(&stage).cloned().unwrap_or(Fact::Done)
    }

    fn late(&mut self, stage: Stage) -> Why {
        Why::Player(format!("{} is late", stage.name()))
    }

    fn tell(&mut self, _id: u64, stage: &'static str) {
        self.told.push(stage);
    }
}

fn walk(now: Instant) -> Walk {
    let to = SwitchTo {
        id: 7,
        address: "203.0.113.4:46060".into(),
        world: None,
        name: "B".into(),
        telemetry: true,
        proximity_voice: true,
        way: SwitchWay::InPlace,
    };
    Walk::new(to, now)
}

/// Walk a frame at a time, a second apart, until it ends, at most `frames`.
fn run(fake: &mut Fake, frames: u32) -> Progress {
    let start = Instant::now();
    let mut walk = walk(start);
    for frame in 0..frames {
        match walk.step(fake, start + Duration::from_secs(1) * frame) {
            Progress::Going => {}
            ended => return ended,
        }
    }
    Progress::Going
}

#[test]
fn the_story_ends_only_after_the_server_let_the_player_in() {
    let mut fake = Fake::default();
    assert_eq!(run(&mut fake, 100), Progress::Done);
    assert_eq!(fake.begun, Stage::ALL);
    assert_eq!(
        fake.told,
        ["covered", "left", "cleared", "joining", "done"],
        "as a switch between two servers tells it"
    );
    let at = |stage| fake.begun.iter().position(|&begun| begun == stage);
    assert!(at(Stage::Join) < at(Stage::Story));
}

#[test]
fn a_failure_before_the_story_gives_it_back_and_a_later_one_does_not() {
    for stage in Stage::ALL {
        for why in [
            Why::Player("no".into()),
            Why::Game("no".into()),
            Why::Cancelled,
        ] {
            let mut fake = Fake::default();
            fake.facts.insert(stage, Fact::Failed(why.clone()));
            let ended = run(&mut fake, 100);
            assert_eq!(fake.begun.last(), Some(&stage), "nothing after it began");
            if stage < Stage::Story {
                assert_eq!(ended, Progress::Back(why));
                assert!(!fake.begun.contains(&Stage::Story));
            } else {
                let word = if why == Why::Cancelled {
                    "cancelled"
                } else {
                    "no"
                };
                assert_eq!(ended, Progress::Lost(format!("{}: {word}", stage.name())));
            }
        }
    }
}

#[test]
fn a_stage_that_waits_past_its_limit_fails_and_a_queue_of_the_server_does_not_count() {
    let mut fake = Fake::default();
    fake.facts.insert(Stage::Ready, Fact::Waiting);
    let limit = Stage::Ready.limit().as_secs() as u32;
    assert_eq!(run(&mut fake, limit), Progress::Going);
    assert_eq!(
        run(&mut fake, limit + 1),
        Progress::Back(Why::Player("ready is late".into()))
    );
    let mut fake = Fake::default();
    fake.facts.insert(Stage::Join, Fact::Held);
    assert_eq!(run(&mut fake, 1_000), Progress::Going);
}

#[test]
fn a_join_whose_frames_never_come_is_seen() {
    let start = Instant::now();
    let limit = Stage::Ready.limit();
    let mut waiting = walk(start);
    assert!(!waiting.never_ran(start));
    assert!(waiting.never_ran(start + limit));
    let mut fake = Fake::default();
    fake.facts.insert(Stage::Ready, Fact::Waiting);
    waiting.step(&mut fake, start);
    assert!(!waiting.never_ran(start + limit), "the frame gives it up");
}

#[test]
fn the_rest_of_the_frame_runs_only_once_the_arrival_began() {
    let start = Instant::now();
    let mut fake = Fake::default();
    fake.facts.insert(Stage::Arrive, Fact::Waiting);
    let mut walk = walk(start);
    for _ in 0..Stage::ALL.len() - 1 {
        walk.step(&mut fake, start);
        assert!(!walk.runs(Stage::Arrive));
    }
    walk.step(&mut fake, start);
    assert!(walk.runs(Stage::Arrive));
}
