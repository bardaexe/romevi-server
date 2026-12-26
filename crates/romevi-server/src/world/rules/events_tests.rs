// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events: who may host, what is refused and what ends one, with a clock
//! the test moves.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::Kind;
use romevi_session::order::{EventAnswer, WorldEvents};
use romevi_session::{Motion, Order, Player, PlayerId, Transform};

use crate::config::EventZone;
use crate::world::decisions::Decisions;
use crate::world::entities::{Lifetimes, Origin, known_models::ModelRules};
use crate::world::events::{EndReason, Events, How, LOOK_EVERY, OWNER, Refusal, Rules, Start};
use crate::world::features::{Features, rules::Scope};
use crate::world::roster::{Requester, Seat};
use crate::world::routing::Sky;
use crate::world::rules::events::EventSettings;
use crate::world::{Moment, World};

pub(super) const CAR_CRASH: u32 = 0x7270_8A7D;
const ATM_MUGGING: u32 = 0x9055_121A;
/// An event that waits for work of its own (it changes the weather).
const HELD_BACK: u32 = 0x0AB5_C84D;
pub(super) const PLACE: u32 = 0x5003_AFC3;
const OTHER_PLACE: u32 = 0x2A4A_8C16;
const COOLDOWN: Duration = Duration::from_secs(180);
/// Two places in one street cell, and one some cells away.
pub(super) const HERE: [f32; 3] = [10.0, 10.0, 0.0];
pub(super) const BESIDE: [f32; 3] = [14.0, 10.0, 0.0];
pub(super) const AWAY: [f32; 3] = [1010.0, 10.0, 0.0];

pub(super) fn settings(change: impl FnOnce(&mut Rules)) -> EventSettings {
    let mut rules = Rules {
        on: true,
        limit: 8,
        spacing: 200.0,
        cooldown: COOLDOWN,
        entities: 24,
    };
    change(&mut rules);
    let on = BTreeMap::from([("world_events".to_owned(), "on".to_owned())]);
    EventSettings {
        rules,
        features: Features::from_convars(&on),
        models: ModelRules::default(),
    }
}

/// A world the test moves through time.
pub(super) struct Stage {
    pub(super) world: World<()>,
    pub(super) now: Instant,
    pub(super) settings: EventSettings,
    /// What the resources answer to a start.
    pub(super) allow: bool,
}

pub(super) fn id(player: u64) -> PlayerId {
    PlayerId::new(player)
}

pub(super) fn member(player: u64) -> Requester {
    Requester {
        id: id(player),
        connection: player + 100,
    }
}

impl Stage {
    /// The players in the world, their games able to host.
    pub(super) fn new(players: &[(u64, [f32; 3])]) -> Self {
        let mut stage = Self {
            world: World::new(),
            now: Instant::now(),
            settings: settings(|_| {}),
            allow: true,
        };
        for (player, at) in players {
            stage.world.players.insert(
                id(*player),
                Player {
                    id: id(*player),
                    name: format!("player {player}"),
                    motion: None,
                },
            );
            stage.move_to(*player, *at);
            let mut seat = Seat::new((), member(*player).connection, stage.now);
            seat.loaded = Some(stage.world.world_epoch);
            stage.world.seats.insert(id(*player), seat);
            stage.world.event_support(&member(*player), true);
        }
        stage
    }

    pub(super) fn move_to(&mut self, player: u64, at: [f32; 3]) {
        let player = self.world.players.get_mut(&id(player)).unwrap();
        player.motion = Some(Motion {
            sequence: 1,
            transform: Some(Transform::new(at, 0.0).unwrap()),
        });
    }

    pub(super) fn moment(&self) -> Moment {
        Moment {
            now: self.now,
            clock: 10_000,
            requires_spawn: false,
        }
    }

    /// `after` later, everyone's game but `silent`'s was heard, and the world looked after: what
    /// each game is told.
    pub(super) fn round_without(&mut self, silent: Option<u64>, after: Duration) -> Decisions {
        self.now += after;
        for (player, seat) in &mut self.world.seats {
            if silent != Some(player.get()) {
                seat.heard = Some(self.now);
            }
        }
        let presences = self.world.presences(self.now, false);
        let lifetimes = Lifetimes {
            abandon: None,
            dead: None,
            streets: crate::world::entities::limits::Limits {
                cell_peds: 12,
                cell_vehicles: 8,
                cell_parked: 16,
                player_peds: 48,
                player_vehicles: 32,
                player_parked: 64,
                closed: false,
            },
            map_objects: None,
        };
        self.world
            .entities
            .maintain(self.now, &presences, lifetimes);
        let settings = self.settings;
        self.world.event_round(|| settings, self.moment())
    }

    pub(super) fn round(&mut self) -> Decisions {
        self.round_without(None, LOOK_EVERY)
    }

    /// `player`'s game says it started an event: the answer.
    pub(super) fn start(&mut self, player: u64, program: u32, entry: u32) -> EventAnswer {
        self.start_told(player, program, entry).0
    }

    /// As [`start`](Self::start), with everything it decided.
    fn start_told(&mut self, player: u64, program: u32, entry: u32) -> (EventAnswer, Decisions) {
        let start = Start {
            reference: 7,
            program,
            entry,
        };
        let settings = self.settings;
        let moment = self.moment();
        let (asked, mut decisions) =
            self.world
                .event_started(&member(player), start, &settings, moment);
        if let Some(asked) = asked {
            assert_eq!(asked.player, id(player));
            let settled = self
                .world
                .event_settled(asked.id, self.allow, &settings, moment);
            decisions.extend(settled);
        }
        let answer = decisions
            .orders
            .iter()
            .find_map(|(to, order)| match order {
                Order::EventAnswer(answer) if *to == id(player) => Some(answer.clone()),
                _ => None,
            })
            .expect("an answer");
        assert_eq!(answer.reference, 7);
        (answer, decisions)
    }

    fn refused(&mut self, player: u64, program: u32, entry: u32) -> u32 {
        let answer = self.start(player, program, entry);
        assert_eq!(answer.event, None);
        answer.code
    }

    fn ended(&mut self, player: u64) -> Decisions {
        let moment = self.moment();
        self.world.event_ended(&member(player), 7, moment).unwrap()
    }

    pub(super) fn running(&self) -> usize {
        self.world.world_events.running().count()
    }
}

/// What `player`'s game was told of hosting.
fn word(decisions: &Decisions, player: u64) -> Option<WorldEvents> {
    decisions.orders.iter().find_map(|(to, order)| match order {
        Order::WorldEvents(word) if *to == id(player) => Some(word.clone()),
        _ => None,
    })
}

/// Why `player`'s game was told to end its event.
pub(super) fn told_end(decisions: &Decisions, player: u64) -> Option<String> {
    decisions.orders.iter().find_map(|(to, order)| match order {
        Order::EventEnd(end) if *to == id(player) => Some(end.reason.clone()),
        _ => None,
    })
}

#[test]
fn of_players_standing_together_one_game_hosts() {
    let mut stage = Stage::new(&[(1, HERE), (2, BESIDE), (3, AWAY)]);
    let told = stage.round();
    let hosts: Vec<bool> = (1..=3)
        .map(|player| word(&told, player).unwrap().may_host)
        .collect();
    assert_eq!(hosts, [true, false, true]);
    assert_eq!(word(&told, 1).unwrap().entities, 24);
    assert_eq!(stage.refused(2, CAR_CRASH, PLACE), Refusal::NotHost as u32);
    // Told once: nothing changed.
    assert!(stage.round().orders.is_empty());
    // Not looked at again before it is time.
    assert!(stage.round_without(None, LOOK_EVERY / 2).orders.is_empty());
}

#[test]
fn a_place_is_run_by_one_game_and_every_game_of_the_bucket_hears_it() {
    let mut stage = Stage::new(&[(1, HERE), (2, AWAY)]);
    stage.round();
    let (answer, told) = stage.start_told(1, CAR_CRASH, PLACE);
    assert_eq!((answer.event, answer.code), (Some(1), 0));
    assert!(!word(&told, 1).unwrap().may_host, "one at a time");
    assert_eq!(word(&told, 2).unwrap().held, [(CAR_CRASH, PLACE)]);
    assert_eq!(stage.refused(2, CAR_CRASH, PLACE), Refusal::Held as u32);
    // The same event at another place is another one.
    assert_eq!(stage.start(2, CAR_CRASH, OTHER_PLACE).event, Some(2));
    // Over: the place is free again and the game rests.
    stage.ended(1);
    assert_eq!(stage.running(), 1);
    let told = stage.round();
    assert!(!word(&told, 1).unwrap().held.contains(&(CAR_CRASH, PLACE)));
    assert_eq!(stage.refused(1, CAR_CRASH, PLACE), Refusal::Cooldown as u32);
    stage.round_without(None, COOLDOWN);
    assert_eq!(stage.start(1, CAR_CRASH, PLACE).event, Some(3));
}

#[test]
fn spacing_and_the_limit_refuse_until_their_cause_goes() {
    let near = [150.0, 10.0, 0.0];
    let mut stage = Stage::new(&[(1, HERE), (2, AWAY)]);
    stage.round();
    stage.start(1, CAR_CRASH, PLACE);
    // Player 2 walks to where the first one runs, into a cell of their own.
    stage.move_to(2, near);
    stage.move_to(1, [-300.0, 10.0, 0.0]);
    stage.round();
    assert_eq!(stage.refused(2, ATM_MUGGING, 1), Refusal::Spacing as u32);
    stage.settings = settings(|rules| rules.limit = 1);
    assert_eq!(stage.refused(2, ATM_MUGGING, 1), Refusal::Limit as u32);
    stage.settings = settings(|rules| rules.spacing = 100.0);
    assert_eq!(stage.start(2, ATM_MUGGING, 1).event, Some(2));
    let refusals: Vec<_> = stage.world.world_events.refusals().collect();
    assert_eq!(refusals, [(Refusal::Limit, 1), (Refusal::Spacing, 1)]);
}

#[test]
fn a_zone_keeps_events_out_and_ends_one_it_is_laid_over() {
    let zone = |radius: f32| EventZone {
        name: "spawn".into(),
        centre: [0.0; 3],
        radius,
    };
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.world.event_zones.add(OWNER, zone(50.0));
    assert!(!word(&stage.round(), 1).unwrap().may_host);
    assert_eq!(stage.refused(1, CAR_CRASH, PLACE), Refusal::Zone as u32);
    stage.world.event_zones.remove(OWNER, "spawn");
    assert!(word(&stage.round(), 1).unwrap().may_host);
    stage.start(1, CAR_CRASH, PLACE);
    stage.round();
    assert_eq!(stage.running(), 1);
    stage.world.event_zones.add(OWNER, zone(50.0));
    assert_eq!(told_end(&stage.round(), 1).as_deref(), Some("zone"));
    assert_eq!(stage.running(), 0);
}

#[test]
fn a_kind_can_be_off_for_one_player_or_all_events_for_everyone() {
    let mut stage = Stage::new(&[(1, HERE), (2, AWAY)]);
    stage.round();
    let sky = (Sky::NOON, stage.now);
    let mut set = |on: Option<bool>| {
        let rule = (Scope::Player(id(1)), "world_events_encounters", on);
        stage.world.set_game_system("duty", rule, sky).unwrap();
    };
    set(Some(false));
    assert_eq!(stage.refused(1, CAR_CRASH, PLACE), Refusal::Kind as u32);
    assert_eq!(stage.start(2, CAR_CRASH, PLACE).event, Some(1));
    // Turned off for everyone, what runs ends and nothing starts.
    stage.settings = settings(|rules| rules.on = false);
    assert_eq!(told_end(&stage.round(), 2).as_deref(), Some("cancelled"));
    assert_eq!(stage.refused(2, ATM_MUGGING, 1), Refusal::Off as u32);
}

#[test]
fn while_the_events_are_off_nobody_is_looked_at_once_each_game_knows() {
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.settings = settings(|rules| rules.on = false);
    assert!(!stage.world.world_events.at_rest(&stage.settings.rules));
    assert!(!word(&stage.round(), 1).unwrap().may_host);
    assert!(stage.world.world_events.at_rest(&stage.settings.rules));
    assert!(stage.round().orders.is_empty());
    // A game that connects again is told, and so is everyone once they are on.
    stage.world.event_support(&member(1), true);
    assert!(!word(&stage.round(), 1).unwrap().may_host);
    stage.settings = settings(|_| {});
    assert!(word(&stage.round(), 1).unwrap().may_host);
}

#[test]
fn an_event_unknown_or_held_back_and_a_game_of_another_build_are_refused() {
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.world.event_support(&member(1), false);
    assert_eq!(word(&stage.round(), 1), None, "it is told nothing");
    assert_eq!(stage.refused(1, CAR_CRASH, PLACE), Refusal::Build as u32);
    assert_eq!(stage.world.world_events.unsupported(), 1);
    stage.world.event_support(&member(1), true);
    stage.round();
    for unknown in [0x72E7_3A29, HELD_BACK] {
        assert_eq!(stage.refused(1, unknown, 0), Refusal::Unknown as u32);
    }
}

#[test]
fn the_host_leaving_ends_its_event() {
    // Out of the server.
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    stage.start(1, CAR_CRASH, PLACE);
    stage.world.remove(id(1));
    stage.round();
    assert_eq!(stage.running(), 0);
    // Its connection gone, its seat kept for it.
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    stage.start(1, CAR_CRASH, PLACE);
    stage.world.seats.get_mut(&id(1)).unwrap().left = Some(stage.now);
    stage.round();
    assert_eq!(stage.running(), 0);
    // Silent for a moment it stays; for long it is gone.
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    stage.start(1, CAR_CRASH, PLACE);
    for _ in 0..5 {
        stage.round_without(Some(1), LOOK_EVERY);
    }
    assert_eq!(stage.running(), 1);
    stage.round();
    for _ in 0..13 {
        stage.round_without(Some(1), LOOK_EVERY);
    }
    assert_eq!(stage.running(), 0);
}

#[test]
fn an_event_left_behind_is_cancelled_after_a_minute() {
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    stage.start(1, CAR_CRASH, PLACE);
    stage.move_to(1, AWAY);
    stage.round_without(None, Duration::from_secs(1));
    assert_eq!(
        told_end(&stage.round_without(None, Duration::from_secs(59)), 1),
        None
    );
    // Back at it for a moment: the minute begins again.
    stage.move_to(1, HERE);
    stage.round();
    stage.move_to(1, AWAY);
    stage.round();
    assert_eq!(
        told_end(&stage.round_without(None, Duration::from_secs(59)), 1),
        None
    );
    let told = stage.round_without(None, Duration::from_secs(1));
    assert_eq!(told_end(&told, 1).as_deref(), Some("cancelled"));
}

#[test]
fn an_event_ends_once_whoever_ends_it() {
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    let event = stage.start(1, CAR_CRASH, PLACE).event.unwrap();
    let moment = stage.moment();
    let mut told = Decisions::default();
    assert!(
        stage
            .world
            .end_event(event, EndReason::Cancelled, moment, &mut told)
    );
    assert_eq!(told_end(&told, 1).as_deref(), Some("cancelled"));
    assert!(
        !stage
            .world
            .end_event(event, EndReason::Cancelled, moment, &mut told)
    );
    // The host's own word of it comes too late and changes nothing.
    assert!(stage.ended(1).orders.is_empty());
}

#[test]
fn a_game_that_connects_again_is_told_again() {
    let mut stage = Stage::new(&[(1, HERE)]);
    assert!(word(&stage.round(), 1).unwrap().may_host);
    assert_eq!(word(&stage.round(), 1), None);
    stage.world.event_support(&member(1), true);
    assert!(word(&stage.round(), 1).unwrap().may_host);
}

#[test]
fn an_event_that_is_over_pays_for_half_a_minute() {
    const LIMIT: i64 = 100;
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    let event = stage.start(1, CAR_CRASH, PLACE).event.unwrap();
    let events = &mut stage.world.world_events;
    assert_eq!(events.reward(id(1), LIMIT, LIMIT, stage.now), None);
    events.take_part(event, id(1), How::Near);
    events.reward_settled(event, id(1), 40, true);
    // What is left of the limit, asked for whole and given back.
    let left = |stage: &mut Stage, after: Duration| {
        let events = &mut stage.world.world_events;
        let reward = events.reward(id(1), LIMIT, LIMIT, stage.now + after)?;
        assert_eq!((reward.event, reward.total), (event, 40));
        events.reward_settled(event, id(1), reward.allowed, false);
        Some(reward.allowed)
    };
    assert_eq!(left(&mut stage, Duration::ZERO), Some(60));
    stage.ended(1);
    assert_eq!(left(&mut stage, Duration::from_secs(30)), Some(60));
    assert_eq!(left(&mut stage, Duration::from_secs(31)), None);
    let events = &mut stage.world.world_events;
    assert_eq!(events.reward(id(2), LIMIT, LIMIT, stage.now), None);
}

#[test]
fn rewards_that_wait_together_stay_within_the_limit() {
    const LIMIT: i64 = 100;
    let mut stage = Stage::new(&[(1, HERE), (2, HERE)]);
    stage.round();
    let event = stage.start(1, CAR_CRASH, PLACE).event.unwrap();
    let now = stage.now;
    let events = &mut stage.world.world_events;
    events.take_part(event, id(1), How::Near);
    events.take_part(event, id(2), How::Near);
    let ask = |events: &mut Events, player: u64| {
        let reward = events.reward(id(player), 70, LIMIT, now).unwrap();
        (reward.total, reward.allowed)
    };
    assert_eq!(ask(events, 1), (0, 70));
    assert_eq!(ask(events, 1), (0, 30), "the first still waits");
    assert_eq!(ask(events, 1), (0, 0));
    assert_eq!(ask(events, 2), (0, 70), "each player has their own");
    events.reward_settled(event, id(1), 70, false);
    events.reward_settled(event, id(1), 30, true);
    assert_eq!(ask(events, 1), (30, 70), "a refused one is given back");
    // The event ends while one waits: it still counts.
    stage.ended(1);
    let events = &mut stage.world.world_events;
    assert_eq!(ask(events, 1), (30, 0));
    events.reward_settled(event, id(1), 70, true);
    assert_eq!(ask(events, 1), (100, 0));
}

#[test]
fn a_start_a_resource_refused_costs_its_game_nothing() {
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    stage.allow = false;
    assert_eq!(stage.refused(1, CAR_CRASH, PLACE), Refusal::Resource as u32);
    assert_eq!(stage.running(), 0);
    // No rest: the game may host at once.
    stage.allow = true;
    assert!(stage.start(1, CAR_CRASH, PLACE).event.is_some());
}

#[test]
fn a_player_an_event_s_person_hurts_takes_part() {
    let mut stage = Stage::new(&[(1, HERE)]);
    stage.round();
    let event = stage.start(1, CAR_CRASH, PLACE).event.unwrap();
    let mut told = Decisions::default();
    // By another player, or by a person of no event: no.
    stage.world.hurt_in_event(id(1), Some(2), &mut told);
    stage.world.hurt_in_event(id(1), None, &mut told);
    assert!(told.resources.is_empty());
    let body = romevi_session::entity::Body {
        position: HERE,
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        doors: 0,
        inputs: Default::default(),
    };
    let origin = Origin::Event { event, host: id(1) };
    let thug = stage
        .world
        .entities
        .create(Kind::Ped, 0xBEEF, &body, origin)
        .unwrap();
    for _ in 0..2 {
        let attacker = Some(u64::from(thug.get()));
        stage.world.hurt_in_event(id(1), attacker, &mut told);
    }
    assert_eq!(told.resources.len(), 1, "once");
    assert_eq!(told.resources[0].1.args[2], "hit");
}
