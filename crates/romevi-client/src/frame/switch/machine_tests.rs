// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::platform::launcher::{SwitchTo, SwitchWay};

use super::machine::{FAILED, Fact, Progress, Stage, Steps, Under};

/// A launcher, a session and a game that answer each stage's fact as told.
#[derive(Default)]
struct Fake {
    /// Frames each stage waits before it is done; a stage not listed is done at once.
    frames: BTreeMap<Stage, u32>,
    /// The stage that fails, and why.
    fails: Option<(Stage, String)>,
    begun: Vec<Stage>,
    told: Vec<(u64, &'static str, Option<String>)>,
    failed: u32,
}

impl Steps for Fake {
    fn begin(&mut self, stage: Stage, _to: &SwitchTo) {
        self.begun.push(stage);
    }

    fn fact(&mut self, stage: Stage, _to: &SwitchTo) -> Fact {
        if let Some((failing, why)) = &self.fails
            && *failing == stage
        {
            return Fact::Failed(why.clone());
        }
        match self.frames.get_mut(&stage) {
            Some(0) | None => Fact::Done,
            Some(left) => {
                *left -= 1;
                Fact::Waiting
            }
        }
    }

    fn tell(&mut self, id: u64, stage: &'static str, reason: Option<String>) {
        self.told.push((id, stage, reason));
    }

    fn failed(&mut self, _to: &SwitchTo) {
        self.failed += 1;
    }
}

fn to() -> SwitchTo {
    SwitchTo {
        id: 7,
        address: "203.0.113.4:46060".into(),
        world: None,
        name: "B".into(),
        telemetry: true,
        proximity_voice: true,
        way: SwitchWay::InPlace,
    }
}

/// Run the switch a frame at a time, `apart`, until it ends; how many frames it took.
fn run(under: &mut Under, fake: &mut Fake, apart: Duration) -> (Progress, u32) {
    let mut now = Instant::now();
    for frame in 1..1_000 {
        match under.step(fake, now) {
            Progress::Going => now += apart,
            ended => return (ended, frame),
        }
    }
    panic!("the switch never ended");
}

#[test]
fn the_stages_run_in_order_each_begun_once_and_the_launcher_hears_each_milestone() {
    let mut fake = Fake::default();
    fake.frames.insert(Stage::Cover, 3);
    fake.frames.insert(Stage::World, 5);
    fake.frames.insert(Stage::Join, 2);
    let mut under = Under::accept(to());
    let (progress, _) = run(&mut under, &mut fake, Duration::from_millis(16));
    assert_eq!(progress, Progress::Done);
    assert_eq!(fake.begun, Stage::ALL);
    let told: Vec<&str> = fake.told.iter().map(|(_, stage, _)| *stage).collect();
    assert_eq!(told, ["covered", "left", "cleared", "joining", "done"]);
    assert!(
        fake.told
            .iter()
            .all(|(id, _, reason)| *id == 7 && reason.is_none())
    );
    assert_eq!(fake.failed, 0);
}

#[test]
fn a_failure_in_any_stage_is_told_with_that_stage_and_leaves_the_cover_up() {
    for stage in Stage::ALL {
        let mut fake = Fake {
            fails: Some((stage, "refused".into())),
            ..Fake::default()
        };
        let mut under = Under::accept(to());
        let (progress, _) = run(&mut under, &mut fake, Duration::from_millis(16));
        let reason = format!("{}: refused", stage.name());
        assert_eq!(
            progress,
            Progress::Failed {
                stage,
                reason: reason.clone()
            }
        );
        assert_eq!(fake.told.last(), Some(&(7, FAILED, Some(reason))));
        assert_eq!(fake.failed, 1, "{stage:?}");
        // Nothing after the failing stage began.
        assert_eq!(fake.begun.last(), Some(&stage));
    }
}

#[test]
fn a_stage_that_waits_past_its_limit_fails() {
    let mut fake = Fake::default();
    fake.frames.insert(Stage::Pages, u32::MAX);
    let mut under = Under::accept(to());
    let apart = Duration::from_secs(1);
    let (progress, frames) = run(&mut under, &mut fake, apart);
    let Progress::Failed { stage, reason } = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(stage, Stage::Pages);
    assert!(
        reason.starts_with("pages: pages did not end within"),
        "{reason}"
    );
    // The stages before took a frame each; pages waited its limit, a second a frame.
    let before = Stage::ALL.iter().position(|&s| s == Stage::Pages).unwrap() as u32;
    assert_eq!(frames, before + Stage::Pages.limit().as_secs() as u32 + 1);
}

#[test]
fn a_server_that_refuses_the_player_is_not_joined_again_by_a_restart() {
    struct Refusing(Fake);
    impl Steps for Refusing {
        fn begin(&mut self, stage: Stage, to: &SwitchTo) {
            self.0.begin(stage, to);
        }
        fn fact(&mut self, stage: Stage, to: &SwitchTo) -> Fact {
            match stage {
                Stage::Join => Fact::Refused("the server is full".into()),
                _ => self.0.fact(stage, to),
            }
        }
        fn tell(&mut self, id: u64, stage: &'static str, reason: Option<String>) {
            self.0.tell(id, stage, reason);
        }
        fn failed(&mut self, to: &SwitchTo) {
            self.0.failed(to);
        }
    }
    let mut steps = Refusing(Fake::default());
    let mut under = Under::accept(to());
    let ended = (0..100)
        .map(|_| under.step(&mut steps, Instant::now()))
        .find(|progress| *progress != Progress::Going);
    assert_eq!(ended, Some(Progress::Refused("the server is full".into())));
    // The launcher restarts the game only when it hears that the switch failed.
    assert!(steps.0.told.iter().all(|(_, stage, _)| *stage != FAILED));
    assert_eq!(steps.0.failed, 0);
}
