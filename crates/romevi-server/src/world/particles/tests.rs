// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The particle effects' rules against a world by hand: who is given what, and when.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use romevi_session::order::particles::Look;
use romevi_session::{Order, PlayerId};

use super::*;

/// The players and entities by hand.
#[derive(Default)]
struct World {
    players: BTreeMap<PlayerId, Seen>,
    entities: BTreeMap<EntityId, ([f32; 3], u32)>,
}

impl World {
    fn join(&mut self, id: u64, at: [f32; 3]) -> PlayerId {
        let player = PlayerId::new(id);
        let seen = Seen {
            bucket: 0,
            position: Some(at),
        };
        self.players.insert(player, seen);
        player
    }
    fn walk(&mut self, player: PlayerId, at: [f32; 3]) {
        if let Some(seen) = self.players.get_mut(&player) {
            seen.position = Some(at);
        }
    }
}

impl View for World {
    fn players(&self) -> Vec<PlayerId> {
        self.players.keys().copied().collect()
    }
    fn player(&self, id: PlayerId) -> Option<Seen> {
        self.players.get(&id).copied()
    }
    fn entity(&self, id: EntityId) -> Option<([f32; 3], u32)> {
        self.entities.get(&id).copied()
    }
}

const FIRE: [f32; 3] = [100.0, 200.0, 30.0];
/// An asset's and an effect's hash, for the tests.
const ASSET: u32 = 0x5A1C_0D2E;
const NAME: u32 = 0x0BAD_CAFE;

fn at(place: Place) -> NewLoop {
    NewLoop {
        asset: ASSET,
        name: NAME,
        place,
        rotation: [0.0; 3],
        look: Look::default(),
        bucket: None,
    }
}

/// What was sent, as `"<player> put <ids>"`, `"<player> stop <ids>"` (`"stop!"` at once) or
/// `"<player> play"`.
fn sent(particles: &mut Particles) -> Vec<String> {
    particles
        .take_sends()
        .into_iter()
        .map(|(player, order)| match order {
            Order::ParticlesPut(put) => {
                let ids: Vec<u32> = put.effects.iter().map(|effect| effect.id).collect();
                format!("{} put {ids:?}", player.get())
            }
            Order::ParticlesStop(stop) => {
                let mark = if stop.at_once { "!" } else { "" };
                format!("{} stop{mark} {:?}", player.get(), stop.ids)
            }
            Order::ParticlePlay(_) => format!("{} play", player.get()),
            other => format!("{} {}", player.get(), other.name()),
        })
        .collect()
}

#[test]
fn a_one_shot_plays_only_in_the_games_near_it_and_in_its_bucket() {
    let (mut world, mut particles) = (World::default(), Particles::default());
    let near = world.join(1, [110.0, 200.0, 30.0]);
    let far = world.join(2, [1000.0, 200.0, 30.0]);
    let elsewhere = world.join(3, FIRE);
    world.players.get_mut(&elsewhere).unwrap().bucket = 4;
    for player in [near, far, elsewhere] {
        particles.ready(&world, player);
    }
    let one = OneShot {
        asset: ASSET,
        name: NAME,
        position: FIRE,
        rotation: [0.0; 3],
        look: Look::default(),
        bucket: Some(0),
    };
    assert_eq!(particles.play(&world, one.clone()), Ok(1));
    assert_eq!(sent(&mut particles), ["1 play"]);
    let everywhere = OneShot {
        bucket: None,
        ..one.clone()
    };
    assert_eq!(particles.play(&world, everywhere), Ok(2));
    let bad = OneShot {
        position: [f32::NAN, 0.0, 0.0],
        ..one
    };
    assert_eq!(particles.play(&world, bad), Err(Problem::State));
}

#[test]
fn a_loop_reaches_a_player_who_comes_near_later_and_leaves_with_some_slack() {
    let (mut world, mut particles, now) = (World::default(), Particles::default(), Instant::now());
    let here = world.join(1, FIRE);
    particles.ready(&world, here);
    let id = particles
        .start(&world, "camp", at(Place::At(FIRE)))
        .unwrap();
    assert_eq!(sent(&mut particles), [format!("1 put [{id}]")]);
    // A player who joins far away is given it as they come near.
    let late = world.join(2, [1000.0, 200.0, 30.0]);
    particles.ready(&world, late);
    assert!(sent(&mut particles).is_empty());
    world.walk(late, [100.0 + REACH - 1.0, 200.0, 30.0]);
    particles.maintain(&world, now);
    assert_eq!(sent(&mut particles), [format!("2 put [{id}]")]);
    // Past the reach but not the leave: kept; past the leave: dropped at once.
    world.walk(late, [100.0 + REACH + 1.0, 200.0, 30.0]);
    particles.maintain(&world, now + MAINTAIN_EVERY);
    assert!(sent(&mut particles).is_empty());
    world.walk(late, [100.0 + LEAVE + 1.0, 200.0, 30.0]);
    particles.maintain(&world, now + MAINTAIN_EVERY * 2);
    assert_eq!(sent(&mut particles), [format!("2 stop! [{id}]")]);
    // Not looked at again before its time.
    world.walk(late, FIRE);
    particles.maintain(&world, now + MAINTAIN_EVERY * 2 + Duration::from_millis(1));
    assert!(sent(&mut particles).is_empty());
}

#[test]
fn a_change_is_put_again_and_a_stop_fades_or_goes_at_once() {
    let (mut world, mut particles) = (World::default(), Particles::default());
    let here = world.join(1, FIRE);
    particles.ready(&world, here);
    let id = particles
        .start(&world, "camp", at(Place::At(FIRE)))
        .unwrap();
    sent(&mut particles);
    particles.set("camp", id, LookChange::Scale(2.0)).unwrap();
    assert_eq!(sent(&mut particles), [format!("1 put [{id}]")]);
    assert_eq!(particles.loop_of("camp", id).unwrap().new.look.scale, 2.0);
    assert_eq!(
        particles.set("camp", id, LookChange::Alpha(2.0)),
        Err(Problem::State)
    );
    assert_eq!(
        particles.set("other", id, LookChange::Alpha(0.5)),
        Err(Problem::Gone),
        "another resource's"
    );
    assert!(!particles.stop("other", id, false));
    assert!(particles.stop("camp", id, false));
    assert_eq!(sent(&mut particles), [format!("1 stop [{id}]")]);
    assert!(!particles.stop("camp", id, true), "stopped already");
}

#[test]
fn a_loop_on_an_entity_is_seen_in_its_bucket_and_goes_with_it() {
    let (mut world, mut particles, now) = (World::default(), Particles::default(), Instant::now());
    let car = EntityId::new(1_048_576).unwrap();
    let here = world.join(1, FIRE);
    particles.ready(&world, here);
    let flare = at(Place::On(car, [0.0, 0.0, 1.0]));
    assert_eq!(
        particles.start(&world, "cars", flare.clone()),
        Err(Problem::Gone)
    );
    world.entities.insert(car, (FIRE, 0));
    let id = particles.start(&world, "cars", flare).unwrap();
    let given = particles.take_sends();
    let [(_, Order::ParticlesPut(put))] = given.as_slice() else {
        panic!("one put: {given:?}");
    };
    assert_eq!(put.effects[0].entity, Some(car.get()));
    assert_eq!(put.effects[0].position, [0.0, 0.0, 1.0], "its offset");
    world.entities.insert(car, (FIRE, 2));
    particles.maintain(&world, now);
    assert_eq!(sent(&mut particles), [format!("1 stop! [{id}]")]);
    world.entities.remove(&car);
    particles.maintain(&world, now + MAINTAIN_EVERY);
    assert!(particles.loop_of("cars", id).is_none(), "gone with its car");
}

#[test]
fn loops_are_bounded_and_a_resource_s_fade_when_it_stops() {
    let (mut world, mut particles) = (World::default(), Particles::default());
    let here = world.join(1, FIRE);
    particles.ready(&world, here);
    for _ in 0..MAX_PER_RESOURCE {
        particles
            .start(&world, "camp", at(Place::At(FIRE)))
            .unwrap();
    }
    assert_eq!(
        particles.start(&world, "camp", at(Place::At(FIRE))),
        Err(Problem::Limit)
    );
    let other = particles
        .start(&world, "other", at(Place::At(FIRE)))
        .unwrap();
    sent(&mut particles);
    particles.stopped("camp");
    let stops = sent(&mut particles);
    assert_eq!(stops.len(), 1);
    assert!(stops[0].starts_with("1 stop ["), "{stops:?}");
    assert!(particles.loops_of("camp").is_empty());
    assert_eq!(particles.loops_of("other"), [other]);
    let far = at(Place::At([f32::MAX, 0.0, 0.0]));
    assert_eq!(particles.start(&world, "other", far), Err(Problem::State));
}

#[test]
fn a_game_that_left_is_given_nothing_more() {
    let (mut world, mut particles, now) = (World::default(), Particles::default(), Instant::now());
    let here = world.join(1, FIRE);
    particles.ready(&world, here);
    world.players.remove(&here);
    particles.maintain(&world, now);
    particles
        .start(&world, "camp", at(Place::At(FIRE)))
        .unwrap();
    assert!(sent(&mut particles).is_empty());
    assert!(particles.ready_ids().is_empty());
}
