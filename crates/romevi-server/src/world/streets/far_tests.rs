// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is far from every player stays with the game that has it, and does not go back and forth.

use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind, Report};
use romevi_session::{DRIVER, PlayerId};

use super::settle::Answer;
use super::tests::{LIMITS, at, lifetimes, ped, settle};
use crate::world::checks::Check;
use crate::world::entities::bounds::Receipt;
use crate::world::entities::hands::Minute;
use crate::world::entities::{self, Origin, Presence, Registry, ReportRules};

/// The rounds of upkeep in a little more than a minute.
const MINUTE: usize = 620;

/// A registry in which player 1 proposed people, at these places along x.
struct Street {
    registry: Registry,
    now: Instant,
    /// The number of the last sync of any game.
    sequence: u32,
    /// The games say nothing of what they simulate.
    silent: bool,
}

impl Street {
    fn new() -> Self {
        Self {
            registry: Registry::default(),
            now: Instant::now(),
            sequence: 0,
            silent: false,
        }
    }

    /// `player`'s game says how all it simulates is.
    fn speaks(&mut self, player: PlayerId) {
        self.sequence += 1;
        self.registry.synced(player, self.sequence, self.now);
        for id in self.registry.simulated_by(player) {
            let entity = self.registry.get(id).expect("still there");
            let report = Report {
                id,
                generation: entity.generation,
                body: entity.body,
            };
            let receipt = Receipt {
                now: self.now,
                player: None,
                rules: ReportRules {
                    place: Check::Off,
                    repair: Check::Off,
                },
            };
            self.registry
                .report_within((player, self.sequence), &report, &receipt);
        }
    }

    /// One round of upkeep with `players` at these places along x.
    fn round(&mut self, players: &[(u64, f32)]) {
        if !self.silent {
            for (player, _) in players {
                self.speaks(PlayerId::new(*player));
            }
        }
        let players: Vec<Presence> = players.iter().map(|(id, x)| at(*id, *x, 10.0)).collect();
        self.registry.maintain(self.now, &players, lifetimes());
        self.now += entities::MAINTAIN_EVERY;
    }

    /// `player`, standing at `x`, brings in someone at `there`.
    fn brings(&mut self, (player, x): (u64, f32), reference: u32, there: f32) -> EntityId {
        let answers = settle(
            &mut self.registry,
            PlayerId::new(player),
            Some([x, 10.0, 0.0]),
            &[ped(reference, there, 10.0)],
            LIMITS,
        );
        match answers[..] {
            [Answer::Accepted(_, id)] => id,
            _ => panic!("{answers:?}"),
        }
    }

    /// Who simulates `id`, and its generation: it rises with each hand-over.
    fn of(&self, id: EntityId) -> (Option<u64>, u32) {
        let entity = self.registry.get(id).expect("still there");
        (
            entity.simulator.map(|player| player.get()),
            entity.generation,
        )
    }
}

#[test]
fn one_far_from_two_games_stays_until_one_comes_near() {
    let mut street = Street::new();
    street.round(&[(1, 60.0)]);
    let id = street.brings((1, 60.0), 1, 100.0);
    street.round(&[(1, 0.0), (2, 200.0)]);
    let (_, generation) = street.of(id);
    for _ in 0..20 {
        street.round(&[(1, 0.0), (2, 200.0)]);
        assert_eq!(street.of(id), (Some(1), generation));
    }
    for _ in 0..20 {
        street.round(&[(1, 0.0), (2, 150.0)]);
    }
    assert_eq!(street.of(id), (Some(2), generation + 1), "theirs, once");
}

/// Two and then three games that walk to and fro over the line up to which one keeps it.
#[test]
fn games_around_the_line_do_not_take_it_from_each_other() {
    for others in [&[(2, 180.0)][..], &[(2, 180.0), (3, 181.0)][..]] {
        let mut street = Street::new();
        street.round(&[(1, 60.0)]);
        let id = street.brings((1, 60.0), 1, 100.0);
        for round in 0..MINUTE {
            // Each 78 to 86 m from it, never the same way at once.
            let sway = |player: u64| 4.0 * ((round as f32 / 5.0) + player as f32 * 2.0).sin();
            let mut players = vec![(1, 18.0 + sway(1))];
            players.extend(others.iter().map(|(id, x)| (*id, x + 2.0 + sway(*id))));
            street.round(&players);
        }
        let minute = street.registry.last_minute;
        assert!(!minute.unsteady(), "{minute:?}");
        assert!(minute.all <= 2, "{minute:?}");
        assert!(street.of(id).0.is_some());
    }
}

/// Two games that say nothing are each given the time to, instead of having it in turns.
#[test]
fn silent_games_do_not_take_it_from_each_other_each_round() {
    let mut street = Street::new();
    street.round(&[(1, 60.0)]);
    let id = street.brings((1, 60.0), 1, 100.0);
    street.silent = true;
    for _ in 0..MINUTE {
        street.round(&[(1, 15.0), (2, 185.0)]);
    }
    let minute = street.registry.last_minute;
    assert!(minute.all <= 8, "{minute:?}");
    // One that speaks again has it, and keeps it.
    street.silent = false;
    for _ in 0..MINUTE {
        street.round(&[(1, 15.0), (2, 185.0)]);
    }
    assert!(street.of(id).0.is_some());
    let minute = street.registry.last_minute;
    assert!(minute.all <= 2, "{minute:?}");
}

#[test]
fn a_holder_who_goes_or_leaves_hands_it_on_or_it_waits() {
    let mut street = Street::new();
    street.round(&[(1, 60.0)]);
    let id = street.brings((1, 60.0), 1, 100.0);
    street.round(&[(1, 0.0), (2, 200.0)]);
    // Beyond where a game may be given it: the other's.
    street.round(&[(1, -60.0), (2, 200.0)]);
    assert_eq!(street.of(id).0, Some(2));
    // The other leaves: player 1 is too far, so it waits for a game and is not lost.
    street.round(&[(1, -60.0)]);
    assert_eq!(street.of(id).0, None);
    street.round(&[(1, 0.0)]);
    assert_eq!(street.of(id).0, Some(1));
}

/// One who has much more to do hands on what is far, once.
#[test]
fn a_busy_holder_hands_it_on_once() {
    let mut street = Street::new();
    street.round(&[(1, 60.0)]);
    let ids: Vec<EntityId> = (0..4)
        .map(|n| street.brings((1, 60.0), n, 100.0 + 3.0 * n as f32))
        .collect();
    for _ in 0..MINUTE {
        street.round(&[(1, 0.0), (2, 200.0)]);
    }
    let minute = street.registry.last_minute;
    assert!(!minute.unsteady(), "{minute:?}");
    assert!(minute.all <= ids.len() as u32, "{minute:?}");
    assert!(ids.iter().all(|id| street.of(*id).0.is_some()));
}

/// Somebody near who has no room for it does not set the two far ones against each other.
#[test]
fn a_full_game_near_it_does_not_make_it_change_hands() {
    let mut street = Street::new();
    street.round(&[(3, 290.0)]);
    // Player 3 has as many people as a game simulates.
    for n in 0..LIMITS.player_peds {
        let there = if n < LIMITS.cell_peds { 150.0 } else { 270.0 };
        street.brings((3, 290.0), n.into(), there + 3.0 * f32::from(n));
    }
    street.round(&[(1, 60.0), (3, 290.0)]);
    let id = street.brings((1, 60.0), 20, 100.0);
    for _ in 0..MINUTE {
        street.round(&[(1, 0.0), (2, 200.0), (3, 178.0)]);
    }
    let minute = street.registry.last_minute;
    assert!(
        minute.most.is_none_or(|(_, times)| times <= 2),
        "{minute:?}"
    );
    assert!(street.of(id).0.is_some());
}

/// A busy game does not hand what is far from it to an idle one that walks to and fro over the line
/// where it would lose it.
#[test]
fn an_idle_game_at_the_far_line_does_not_get_it_again_and_again() {
    let mut street = Street::new();
    street.round(&[(1, 60.0)]);
    for n in 0..4 {
        street.brings((1, 60.0), n, 100.0 + 3.0 * n as f32);
    }
    let id = street.brings((1, 120.0), 9, 140.0);
    for round in 0..MINUTE {
        // 146 to 154 m from it.
        let sway = 4.0 * (round as f32 / 5.0).sin();
        street.round(&[(1, 50.0), (2, 290.0 + sway)]);
    }
    let minute = street.registry.last_minute;
    assert!(
        minute.most.is_none_or(|(_, times)| times <= 2),
        "{minute:?}"
    );
    assert!(street.of(id).0.is_some());
}

/// Players who take turns at the wheel do not make a car go back and forth.
#[test]
fn a_new_driver_is_not_counted() {
    let mut street = Street::new();
    let players = [(1, 0.0), (2, 4.0)];
    let there = Body::at([2.0, 10.0, 0.0], 0.0);
    let car = street
        .registry
        .create(
            Kind::Vehicle,
            0xC0FFEE,
            &there,
            Origin::Resource("taxi".into()),
        )
        .expect("a car");
    for round in 0..MINUTE {
        if round % 50 == 0 {
            let (off, on) = if round % 100 == 0 { (2, 1) } else { (1, 2) };
            street.registry.leave(PlayerId::new(off));
            street
                .registry
                .sit(PlayerId::new(on), car, DRIVER, None, true, street.now)
                .expect("at the wheel");
        }
        street.round(&players);
    }
    assert!(street.of(car).1 > 10, "it did change hands");
    let minute = street.registry.last_minute;
    assert!(minute.all <= 1, "{minute:?}");
}

#[test]
fn a_minute_counts_who_changed_hands_most() {
    let calm = Minute::default();
    assert!(!calm.unsteady());
    let id = EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE));
    let most = |times| Minute {
        all: times,
        entities: 1,
        most: id.map(|id| (id, times)),
    };
    assert!(!most(6).unsteady() && most(7).unsteady());
}
