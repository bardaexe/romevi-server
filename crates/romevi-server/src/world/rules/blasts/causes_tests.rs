// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game may report of explosions and fires: near its player, or with a cause the server
//! knows of; and how many in a minute.
use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};
use romevi_session::entity::{Body, Kind};
use romevi_session::packet::ToServer;
use romevi_session::{Motion, Order, Player, PlayerId, Transform};

use super::Timing;
use crate::world::blasts::ClaimRules;
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::Origin;
use crate::world::fights::Claim;
use crate::world::roster::{Requester, Seat};
use crate::world::{Moment, World};

const ROCKET: u32 = 38;
const CAR: u32 = 5;
const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// Farther from the claimer than a blast needs no cause.
const FAR: [f32; 3] = [1000.0, 0.0, 0.0];

/// Player 1 at the origin and player 2 at 1000 m, both in the world.
fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for (id, at) in [(1, [0.0; 3]), (2, FAR)] {
        let id = PlayerId::new(id);
        let motion = Motion {
            sequence: 1,
            transform: Some(Transform::new(at, 0.0).unwrap()),
        };
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(motion),
            },
        );
        let mut seat = Seat::new((), id.get(), now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
    }
    world
}

fn member(id: u64) -> Requester {
    Requester {
        id: PlayerId::new(id),
        connection: id,
    }
}

fn timing(now: Instant, check: Check) -> Timing {
    Timing {
        moment: Moment {
            now,
            clock: 10_000,
            requires_spawn: false,
        },
        window: 200,
        sight: Default::default(),
        claims: ClaimRules {
            check,
            ..ClaimRules::default()
        },
    }
}

fn explosion(at: [f32; 3]) -> Explosion {
    Explosion {
        seen: 10_000,
        kind: ROCKET,
        at,
        scale: 1.0,
        own: false,
        weapon: 0,
        projectile: None,
        vehicle: None,
    }
}

fn fire(at: [f32; 3]) -> Ignition {
    Ignition {
        at,
        on: Burning::World,
        player: None,
        vehicle: None,
        own: false,
        weapon: 0,
    }
}

fn claim(world: &mut World<()>, packet: ToServer, timing: Timing) -> Decisions {
    world
        .blast_claim(&member(1), &packet, timing)
        .unwrap()
        .unwrap()
}

/// Why the claimer was told no; none when it was taken.
fn refused(decisions: &Decisions) -> Option<u32> {
    decisions.orders.iter().find_map(|(_, order)| match order {
        Order::BlastRefused(refused) => Some(refused.code),
        _ => None,
    })
}

const CAUSE: Option<u32> = Some(Refusal::Rules as u32);

#[test]
fn a_far_blast_without_a_cause_is_logged_or_refused_as_the_owner_says() {
    let now = Instant::now();
    for packet in [
        ToServer::Explosion(explosion(FAR)),
        ToServer::Fire(fire(FAR)),
    ] {
        let mut off = world(now);
        let decided = claim(&mut off, packet.clone(), timing(now, Check::Off));
        assert_eq!(refused(&decided), None);
        assert!(decided.findings.is_empty());

        let mut log = world(now);
        let decided = claim(&mut log, packet.clone(), timing(now, Check::Log));
        assert_eq!(refused(&decided), None, "taken as before");
        assert!(!decided.resources.is_empty());
        assert_eq!(decided.findings.len(), 1);
        assert!(!decided.findings[0].refused);

        let mut refuse = world(now);
        let decided = claim(&mut refuse, packet, timing(now, Check::Refuse));
        assert_eq!(refused(&decided), CAUSE);
        assert!(decided.findings[0].refused);
        assert!(decided.resources.is_empty() && decided.harms.is_empty());
    }
    assert_eq!(ClaimRules::default().check, Check::Log);
}

#[test]
fn a_blast_near_its_player_is_taken_and_its_reporter_told_whoever_is_blamed() {
    let now = Instant::now();
    let mut world = world(now);
    let decided = claim(
        &mut world,
        ToServer::Explosion(explosion([140.0, 0.0, 0.0])),
        timing(now, Check::Refuse),
    );
    assert_eq!(refused(&decided), None);
    assert!(decided.findings.is_empty());
    let (source, event) = &decided.resources[0];
    assert_eq!(*source, 1, "the game that reported it");
    assert!(event.args[0]["owner"].is_null(), "blamed on nobody");
}

#[test]
fn the_end_of_a_projectile_of_theirs_is_taken_however_far() {
    let now = Instant::now();
    let mut world = world(now);
    let launch = Launch {
        id: 1,
        weapon: 1,
        at: [0.0, 0.0, 1.0],
        velocity: [100.0, 0.0, 0.0],
    };
    let strict = |now| timing(now, Check::Refuse);
    claim(&mut world, ToServer::Projectile(launch), strict(now));
    let landed = now + Duration::from_secs(9);
    let mut detonation = explosion(FAR);
    detonation.projectile = Some(1);
    let decided = claim(&mut world, ToServer::Explosion(detonation), strict(landed));
    assert_eq!(refused(&decided), None);
    // What it set off near there is taken too, but nothing that one set off in turn.
    let near = [FAR[0] + 25.0, 0.0, 0.0];
    let decided = claim(&mut world, ToServer::Fire(fire(near)), strict(landed));
    assert_eq!(refused(&decided), None);
    let farther = [FAR[0] + 50.0, 0.0, 0.0];
    let decided = claim(&mut world, ToServer::Fire(fire(farther)), strict(landed));
    assert_eq!(refused(&decided), CAUSE);
    // Later nothing is its aftermath any more.
    let later = landed + Duration::from_secs(20);
    let decided = claim(&mut world, ToServer::Fire(fire(near)), strict(later));
    assert_eq!(refused(&decided), CAUSE);
}

#[test]
fn a_blast_where_a_shot_of_theirs_went_is_taken() {
    let now = Instant::now();
    let mut world = world(now);
    let shoot = |world: &mut World<()>, origin: [f32; 3]| {
        let shot = Claim {
            seen: 10_000,
            weapon: 0,
            origin,
            direction: [1.0, 0.0, 0.0],
            hit: None,
            shooter: None,
            pull: 0,
        };
        let strict = timing(now, Check::Refuse);
        world
            .shot(
                &member(1),
                shot,
                strict.moment,
                (200, &Default::default(), Default::default()),
            )
            .unwrap();
    };
    let strict = timing(now, Check::Refuse);
    // A shot that did not leave near them is nobody's cause.
    shoot(&mut world, [500.0, 0.0, 0.0]);
    let decided = claim(&mut world, ToServer::Explosion(explosion(FAR)), strict);
    assert_eq!(refused(&decided), CAUSE);
    shoot(&mut world, [1.0, 0.0, 1.0]);
    let decided = claim(&mut world, ToServer::Explosion(explosion(FAR)), strict);
    assert_eq!(refused(&decided), None);
}

#[test]
fn a_vehicle_their_game_simulates_explodes_where_it_is() {
    let now = Instant::now();
    let mut world = world(now);
    let me = PlayerId::new(1);
    let car = world
        .entities
        .create(
            Kind::Vehicle,
            MODEL,
            &Body::at(FAR, 0.0),
            Origin::Player(me),
        )
        .unwrap();
    world.entities.hand(car, Some(me));
    let strict = timing(now, Check::Refuse);
    let mut wreck = explosion([500.0, 0.0, 0.0]);
    wreck.kind = CAR;
    wreck.vehicle = Some(u64::from(car.get()));
    let decided = claim(&mut world, ToServer::Explosion(wreck), strict);
    assert_eq!(refused(&decided), CAUSE, "not where the vehicle is");
    wreck.at = [FAR[0] + 10.0, 0.0, 0.0];
    let decided = claim(&mut world, ToServer::Explosion(wreck), strict);
    assert_eq!(refused(&decided), None);
}

#[test]
fn a_resource_s_explosion_sets_off_what_is_near_it() {
    let now = Instant::now();
    let mut world = world(now);
    let strict = timing(now, Check::Refuse);
    let blast = Blast::Explode {
        at: FAR,
        kind: ROCKET,
        scale: 1.0,
        owner: None,
    };
    world.blast_order("arena", blast, strict);
    let decided = claim(&mut world, ToServer::Explosion(explosion(FAR)), strict);
    assert_eq!(refused(&decided), None);
}

#[test]
fn a_player_burns_where_they_are_and_another_only_near_the_one_who_reports_it() {
    let now = Instant::now();
    let mut world = world(now);
    let mut strict = timing(now, Check::Refuse);
    strict.claims.reach = 0.0;
    let on = |player: u64, at| Ignition {
        on: Burning::Player,
        player: Some(player),
        ..fire(at)
    };
    let own = claim(&mut world, ToServer::Fire(on(1, [2.0, 0.0, 0.0])), strict);
    assert_eq!(refused(&own), None);
    // A blast of theirs there is no cause to set another player alight.
    world.blasts.trace(FAR, 0, now);
    let far = claim(&mut world, ToServer::Fire(on(2, FAR)), strict);
    assert_eq!(refused(&far), CAUSE);
    strict.claims.reach = 1500.0;
    let near = claim(&mut world, ToServer::Fire(on(2, FAR)), strict);
    assert_eq!(refused(&near), None);
}

#[test]
fn a_game_reports_so_many_in_a_minute() {
    let start = Instant::now();
    let mut world = world(start);
    let at = |seconds| {
        let mut timing = timing(start + Duration::from_secs(seconds), Check::Refuse);
        timing.claims.per_minute = 3;
        timing
    };
    let here = || ToServer::Explosion(explosion([5.0, 0.0, 0.0]));
    for second in 0..3 {
        assert_eq!(refused(&claim(&mut world, here(), at(second))), None);
    }
    let over = claim(&mut world, here(), at(3));
    assert_eq!(refused(&over), Some(Refusal::Rules as u32));
    // What the rule only logs is taken; no limit is none.
    let mut log = at(4);
    log.claims.check = Check::Log;
    assert_eq!(refused(&claim(&mut world, here(), log)), None);
    let mut none = at(5);
    none.claims.per_minute = 0;
    assert_eq!(refused(&claim(&mut world, here(), none)), None);
    assert_eq!(
        refused(&claim(&mut world, here(), at(60))),
        None,
        "a new minute"
    );
}
