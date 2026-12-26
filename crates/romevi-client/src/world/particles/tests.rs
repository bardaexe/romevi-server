// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The particle effects against a fake of the game's natives: what each order makes the frame do.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::order::particles::{Look, Looped};
use romevi_session::order::{ParticlePlay, ParticlesPut, ParticlesStop};

use super::keep::{
    ASSET_KEPT, Effects, MAX_WAITING, PLAY_WAIT, START_AGAIN, STARTS_PER_FRAME, Stage,
};
use super::take;

/// An asset's hash, for the tests.
const ASSET: u32 = 7;

/// The game's effects by hand, and every call made, in order.
#[derive(Default)]
struct Fake {
    next: i32,
    live: BTreeSet<i32>,
    loaded: BTreeSet<u32>,
    entities: BTreeMap<u32, u128>,
    /// The loops the game does not start.
    unknown: BTreeSet<u32>,
    calls: Vec<String>,
}

impl Fake {
    fn calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }
}

impl Stage for Fake {
    fn loaded(&mut self, asset: u32) -> bool {
        let loaded = self.loaded.contains(&asset);
        if !loaded {
            self.calls.push(format!("request {asset}"));
        }
        loaded
    }
    fn release(&mut self, asset: u32) {
        self.loaded.remove(&asset);
        self.calls.push(format!("release {asset}"));
    }
    fn play(&mut self, play: &ParticlePlay) {
        self.calls.push(format!("play {}", play.name));
    }
    fn start(&mut self, effect: &Looped, on: Option<u128>) -> Option<i32> {
        if self.unknown.contains(&effect.id) {
            return None;
        }
        self.next += 1;
        self.live.insert(self.next);
        self.calls.push(match on {
            Some(copy) => format!("start {} on {copy} as {}", effect.id, self.next),
            None => format!("start {} as {}", effect.id, self.next),
        });
        Some(self.next)
    }
    fn look(&mut self, handle: i32, look: &Look) {
        self.calls.push(format!("look {handle} {}", look.scale));
    }
    fn exists(&mut self, handle: i32) -> bool {
        self.live.contains(&handle)
    }
    fn end(&mut self, handle: i32, at_once: bool) {
        self.live.remove(&handle);
        let how = if at_once { "remove" } else { "stop" };
        self.calls.push(format!("{how} {handle}"));
    }
    fn entity(&mut self, id: u32) -> Option<u128> {
        self.entities.get(&id).copied()
    }
}

fn looped(id: u32) -> Looped {
    Looped {
        id,
        asset: ASSET,
        name: 9,
        position: [1.0, 2.0, 3.0],
        rotation: [0.0; 3],
        entity: None,
        look: Look::default(),
    }
}

fn put(effects: &mut Effects, list: Vec<Looped>) {
    let order = Order::ParticlesPut(ParticlesPut { effects: list });
    take(effects, &order, Instant::now());
}

fn one_shot(name: u32) -> ParticlePlay {
    ParticlePlay {
        asset: ASSET,
        name,
        position: [0.0; 3],
        rotation: [0.0; 3],
        look: Look::default(),
    }
}

#[test]
fn a_one_shot_waits_for_its_asset_without_holding_the_frame_and_is_given_up_late() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    effects.play(one_shot(1), now);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), [format!("request {ASSET}")]);
    game.loaded.insert(ASSET);
    effects.frame(&mut game, true, now + Duration::from_secs(2));
    assert_eq!(game.calls(), ["play 1"]);
    effects.frame(&mut game, true, now + Duration::from_secs(3));
    assert!(game.calls().is_empty(), "played once");
    // One that waited too long is not played; at most a few wait.
    game.loaded.clear();
    effects.play(one_shot(2), now);
    effects.frame(&mut game, true, now + PLAY_WAIT + Duration::from_millis(1));
    game.loaded.insert(ASSET);
    effects.frame(&mut game, true, now + PLAY_WAIT * 2);
    assert!(!game.calls().contains(&"play 2".to_owned()));
    for name in 0..MAX_WAITING as u32 + 5 {
        effects.play(one_shot(name), now);
    }
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls().len(), MAX_WAITING);
}

#[test]
fn a_loop_starts_once_loaded_and_a_put_again_changes_only_its_look() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    put(&mut effects, vec![looped(3)]);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), [format!("request {ASSET}")]);
    game.loaded.insert(ASSET);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["start 3 as 1", "look 1 1"]);
    effects.frame(&mut game, true, now);
    assert!(game.calls().is_empty());
    let mut bigger = looped(3);
    bigger.look.scale = 2.0;
    put(&mut effects, vec![bigger.clone()]);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["look 1 2"]);
    // Another place is another loop of the game's.
    bigger.position = [5.0, 5.0, 5.0];
    put(&mut effects, vec![bigger]);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["remove 1", "start 3 as 2", "look 2 2"]);
}

#[test]
fn a_loop_on_an_entity_waits_for_its_copy_and_follows_a_new_one() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    game.loaded.insert(ASSET);
    let flare = Looped {
        entity: Some(1_048_576),
        ..looped(4)
    };
    put(&mut effects, vec![flare]);
    effects.frame(&mut game, true, now);
    assert!(game.calls().is_empty(), "no copy yet");
    game.entities.insert(1_048_576, 70);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["start 4 on 70 as 1", "look 1 1"]);
    game.entities.insert(1_048_576, 71);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["remove 1", "start 4 on 71 as 2", "look 2 1"]);
}

#[test]
fn stops_fade_or_go_lost_loops_start_again_and_out_of_the_world_none_runs() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    game.loaded.insert(ASSET);
    put(&mut effects, vec![looped(1), looped(2)]);
    effects.frame(&mut game, true, now);
    game.calls();
    game.live.remove(&1);
    effects.frame(&mut game, true, now);
    assert!(game.calls().is_empty(), "not at once");
    let now = now + START_AGAIN;
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["start 1 as 3", "look 3 1"]);
    effects.frame(&mut game, false, now);
    assert_eq!(game.calls(), ["remove 3", "remove 2"]);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls().len(), 4, "both start again");
    let stop = Order::ParticlesStop(ParticlesStop {
        ids: vec![1],
        at_once: false,
    });
    take(&mut effects, &stop, now);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["stop 4"]);
    effects.clear();
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["remove 5"]);
    effects.release_all(&mut game);
    assert!(!effects.held());
}

#[test]
fn a_loop_the_game_does_not_start_holds_up_no_other_and_is_tried_again_later() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    game.loaded.insert(ASSET);
    game.unknown = (0..STARTS_PER_FRAME as u32).collect();
    let last = STARTS_PER_FRAME as u32;
    put(&mut effects, (0..=last).map(looped).collect());
    effects.frame(&mut game, true, now);
    assert_eq!(effects.counts().1, 0);
    effects.frame(&mut game, true, now);
    assert_eq!(effects.counts().1, 1, "the one the game knows runs");
    game.unknown.clear();
    effects.frame(&mut game, true, now);
    assert_eq!(effects.counts().1, 1);
    effects.frame(&mut game, true, now + START_AGAIN);
    assert_eq!(effects.counts().1, STARTS_PER_FRAME + 1);
}

#[test]
fn at_most_a_few_loops_start_a_frame_and_bad_looks_are_not_taken() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    game.loaded.insert(ASSET);
    put(&mut effects, (0..20).map(looped).collect());
    effects.frame(&mut game, true, now);
    assert_eq!(effects.counts(), (20, STARTS_PER_FRAME));
    let mut bad = looped(99);
    bad.look.alpha = 5.0;
    put(&mut effects, vec![bad]);
    assert_eq!(effects.counts().0, 20);
}

#[test]
fn an_asset_is_let_go_a_while_after_the_last_effect_that_needed_it() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    game.loaded.insert(ASSET);
    effects.play(one_shot(1), now);
    effects.frame(&mut game, true, now);
    assert_eq!(game.calls(), ["play 1"]);
    // A loop that runs keeps it, however long.
    put(&mut effects, vec![looped(3)]);
    let much_later = now + ASSET_KEPT * 5;
    effects.frame(&mut game, true, much_later);
    assert!(!game.calls().iter().any(|call| call.starts_with("release")));
    effects.stop(&[3], false);
    effects.frame(&mut game, true, much_later + ASSET_KEPT);
    assert_eq!(game.calls(), ["stop 1"], "what it gave off still fades");
    assert!(effects.held(), "the asset is still the game's");
    effects.frame(
        &mut game,
        true,
        much_later + ASSET_KEPT + Duration::from_secs(1),
    );
    assert_eq!(game.calls(), [format!("release {ASSET}")]);
    assert!(!effects.held());
    // Needed again, it is asked for again.
    let again = much_later + ASSET_KEPT * 2;
    effects.play(one_shot(2), again);
    effects.frame(&mut game, true, again);
    assert_eq!(game.calls(), [format!("request {ASSET}")]);
}

#[test]
fn leaving_the_server_lets_every_asset_go_at_once() {
    let (mut effects, mut game, now) = (Effects::default(), Fake::default(), Instant::now());
    game.loaded.insert(ASSET);
    put(&mut effects, vec![looped(3)]);
    effects.frame(&mut game, true, now);
    effects.clear();
    effects.frame(&mut game, false, now);
    effects.release_all(&mut game);
    assert_eq!(game.calls().last(), Some(&format!("release {ASSET}")));
    assert!(!effects.held());
}
