// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `WorldEvent` from scripts: its hooks in their order, its rules and zones, and what it says of an
//! event that runs and of one that is over.

use std::sync::Arc;
use std::time::Instant;

use romevi_session::entity::Kind;
use romevi_session::packet::Ambient;
use romevi_session::{Motion, Player, PlayerId, Transform};
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::{Seat, SeatLink};
use crate::resources::hooks::EntityHooks;
use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use crate::world::Moment;
use crate::world::decisions::Decisions;
use crate::world::events::{How, LOOK_EVERY, Start};
use crate::world::money::{Answer, Cause, Change, Gained, Proposal, Purse};
use crate::world::roster::Requester;

const CAR_CRASH: u32 = 0x7270_8A7D;
const PLACE: u32 = 0x5003_AFC3;
const HOST: PlayerId = PlayerId::new(1);

const SCRIPT: &str = r#"
WorldEvent.AddFreeZone('spawn', Vector3(5000.0, 0.0, 0.0), 50.0)
WorldEvent.OnStarting(function(event, player)
    seen('starting', event.Name, event.Kind, player.Id, event:IsRunning())
    if refuse then return false end
end)
WorldEvent.OnStarted(function(event)
    kept = event
    seen('started', event.Id, event:GetHost().Id, #WorldEvent.All(), WorldEvent.Get(event.Id) == event)
end)
WorldEvent.OnPlayerTookPart(function(event, player, how) seen('part', player.Id, how, #event:GetPlayers()) end)
WorldEvent.OnRewarding(function(event, player, reward)
    seen('rewarding', reward.amount, reward.total)
    if reward.amount == 13 then return false end
end)
Player.OnMoneyChanging(function(player, change) seen('money', change.new - change.old, change.event and change.event.Name) end)
WorldEvent.OnEnded(function(event, reason) seen('ended', event == kept, reason, event:IsRunning(), event:GetHost()) end)
Command.Register('refuse', function() refuse = true end)
Command.Register('cancel', function()
    local ok, why = kept:Cancel()
    seen('cancel', ok, why)
end)
Command.Register('rules', function()
    seen('unknown', pcall(WorldEvent.SetAllowed, 'carcrush', false))
    seen('kept off', WorldEvent.SetAllowed('carcrash', false))
    seen('zones', WorldEvent.RemoveFreeZone('spawn'), WorldEvent.RemoveFreeZone('spawn'))
    local known = 0
    for _, event in ipairs(WorldEvent.GetNames()) do
        if event.name == 'carcrash' then seen('name', event.kind, event.available) end
        known = known + 1
    end
    seen('known', known > 100)
end)
"#;

/// A server with one player in the world whose game may host, and the script on it.
struct Stage {
    _fixture: Fixture,
    _server: crate::Server,
    shared: Arc<Hub>,
    host: Host,
    hooks: EntityHooks,
    now: Instant,
}

impl Stage {
    fn new() -> Self {
        let fixture = Fixture::new();
        fixture.resource("watch", "scripts = ['server.lua']", SCRIPT);
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let shared = Arc::clone(&server.shared);
        for (name, value) in [("world_events", "on"), ("world_event_cooldown", "0")] {
            let mut convars = shared.convars.write().unwrap();
            convars.insert(name.into(), value.into());
        }
        let mut host = Host::with_world(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["watch".into()],
            Some(Arc::downgrade(&shared)),
        )
        .unwrap();
        assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
        host.players(vec![player(HOST.get())]);
        let now = Instant::now();
        enter_world(&shared, now);
        Self {
            _fixture: fixture,
            _server: server,
            shared,
            host,
            hooks: EntityHooks::default(),
            now,
        }
    }

    fn moment(&self) -> Moment {
        Moment {
            now: self.now,
            clock: 0,
            requires_spawn: false,
        }
    }

    /// The game starts the event and the script is asked, as the service asks it: its id when the
    /// script let it, and what the script said.
    fn start(&mut self) -> (Option<u32>, Vec<Vec<Value>>) {
        let start = Start {
            reference: 7,
            program: CAR_CRASH,
            entry: PLACE,
        };
        let (settings, moment) = (self.shared.event_settings(), self.moment());
        let (asked, _) = self
            .shared
            .world(|world| world.event_started(&member(), start, &settings, moment));
        let asked = asked.expect("nothing else refuses it");
        let event = self.shared.event_named(asked.id).unwrap();
        let allowed = super::starting(&mut self.host.runtime, &event, asked.player.get());
        let decisions = self
            .shared
            .world(|world| world.event_settled(asked.id, allowed, &settings, moment));
        (allowed.then_some(asked.id), self.told(decisions))
    }

    /// What the world told the resources, handed to their hooks: what the script said.
    fn told(&mut self, decisions: Decisions) -> Vec<Vec<Value>> {
        let events = decisions.resources;
        crate::resources::thread::tell_events(
            &self.shared,
            &mut self.host,
            &mut self.hooks,
            events,
        );
        self.said()
    }

    fn said(&mut self) -> Vec<Vec<Value>> {
        self.host.outgoing();
        let errors = &self.host.runtime.errors;
        assert!(errors.is_empty(), "{errors:?}");
        seen(&mut self.host)
    }

    fn run(&mut self, line: &str) -> Vec<Vec<Value>> {
        self.host.console(line).unwrap();
        self.said()
    }
}

/// [`HOST`] stands in the world, their game heard from, populates the streets around them and
/// may host.
fn enter_world(shared: &Hub, now: Instant) {
    let lifetimes = shared.lifetimes();
    shared.world(|world| {
        let pose = Transform::new([10.0, 10.0, 0.0], 0.0).unwrap();
        world.players.insert(
            HOST,
            Player {
                id: HOST,
                name: "ada".into(),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(pose),
                }),
            },
        );
        let link = SeatLink::new("token".into(), None);
        let mut seat = Seat::new(link, member().connection, now);
        seat.loaded = Some(world.world_epoch);
        seat.heard = Some(now);
        seat.account = Some("account:acc1".into());
        world.seats.insert(HOST, seat);
        world.event_support(&member(), true);
        let presences = world.presences(now, false);
        world.entities.maintain(now, &presences, lifetimes);
    });
}

fn member() -> Requester {
    Requester {
        id: HOST,
        connection: 1,
    }
}

#[test]
fn an_event_s_hooks_come_once_and_in_order() {
    let mut stage = Stage::new();
    let (event, said) = stage.start();
    let event = event.unwrap();
    assert_eq!(
        said,
        [
            vec![
                json!("starting"),
                json!("carcrash"),
                json!("encounters"),
                json!(1),
                json!(false)
            ],
            vec![
                json!("started"),
                json!(event),
                json!(1),
                json!(1),
                json!(true)
            ],
        ]
    );
    // One of its people beside the host: the host takes part, once.
    let settings = stage.shared.event_settings();
    let walker = Ambient {
        reference: 1,
        kind: Kind::Ped.code(),
        model: 0xBEEF,
        position: [14.0, 10.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    };
    let moment = stage.moment();
    stage.shared.world(|world| {
        let made = (event, std::slice::from_ref(&walker), &[][..]);
        world
            .event_shared(&member(), made, &settings, moment)
            .unwrap();
    });
    for taking_part in [true, false] {
        stage.now += LOOK_EVERY;
        let moment = stage.moment();
        let decisions = stage
            .shared
            .world(|world| world.event_round(|| settings, moment));
        let said = stage.told(decisions);
        let part = vec![json!("part"), json!(1), json!("near"), json!(1)];
        assert_eq!(said, if taking_part { vec![part] } else { vec![] });
    }
    // Its cash is asked about, then the money's own hook with the event's name.
    let gain = |amount: i64| Proposal {
        player: HOST.get(),
        account: "acc1".into(),
        change: Change::Add(Purse::Cash, amount),
        cause: Cause::Gain,
        event: Some(Gained { event, total: 40 }),
        fill_up: None,
    };
    assert!(!stage.host.money_asked(&gain(25)).refused);
    assert!(
        stage.host.money_asked(&gain(13)).refused,
        "refused by the script"
    );
    assert_eq!(
        stage.said(),
        [
            vec![json!("rewarding"), json!(25), json!(40)],
            vec![json!("money"), json!(25), json!("carcrash")],
            vec![json!("rewarding"), json!(13), json!(40)],
        ]
    );
    let moment = stage.moment();
    let ended = stage
        .shared
        .world(|world| world.event_ended(&member(), 7, moment).unwrap());
    assert_eq!(
        stage.told(ended),
        [vec![
            json!("ended"),
            json!(true),
            json!("finished"),
            json!(false),
            Value::Null
        ]]
    );
}

#[test]
fn a_script_refuses_a_start_and_cancels_what_runs() {
    let mut stage = Stage::new();
    let (event, _) = stage.start();
    assert_eq!(
        stage.run("cancel"),
        [vec![json!("cancel"), json!(true), Value::Null]]
    );
    assert!(stage.shared.running_events().is_empty());
    assert!(!stage.shared.cancel_event(event.unwrap()));
    assert_eq!(
        stage.run("cancel"),
        [vec![json!("cancel"), json!(false), json!("gone")]]
    );
    stage.run("refuse");
    let (event, said) = stage.start();
    assert_eq!(event, None);
    let names: Vec<&Value> = said.iter().map(|values| &values[0]).collect();
    assert_eq!(names, ["starting", "ended"]);
    assert_eq!(said[1][2], json!("refused"));
}

#[test]
fn a_script_s_rules_and_zones_are_its_own_and_go_with_it() {
    let mut stage = Stage::new();
    let zone = |stage: &Stage| {
        let shared = &stage.shared;
        shared.world(|world| world.event_zones.hold([5000.0, 0.0, 0.0]))
    };
    assert!(zone(&stage));
    let said = stage.run("rules");
    assert_eq!(said[0][1], json!(false));
    let error = said[0][2].as_str().unwrap();
    assert!(error.contains("did you mean 'carcrash'?"), "{error}");
    assert_eq!(said[1], [json!("kept off"), json!(true)]);
    assert_eq!(said[2], [json!("zones"), json!(true), json!(false)]);
    assert_eq!(said[3], [json!("name"), json!("encounters"), json!(false)]);
    assert_eq!(said[4], [json!("known"), json!(true)]);
    let start = Start {
        reference: 7,
        program: CAR_CRASH,
        entry: PLACE,
    };
    let (settings, moment) = (stage.shared.event_settings(), stage.moment());
    let started = |stage: &Stage| {
        stage.shared.world(|world| {
            let (asked, _) = world.event_started(&member(), start, &settings, moment);
            asked.is_some()
        })
    };
    assert!(!started(&stage));
    stage.shared.resource_stopped("watch");
    assert!(started(&stage));
}

#[test]
fn an_event_pays_up_to_the_owner_s_limit() {
    let mut stage = Stage::new();
    let shared = Arc::clone(&stage.shared);
    let limit = |amount: &str| {
        let mut convars = shared.convars.write().unwrap();
        convars.insert("world_event_reward_limit".into(), amount.into());
    };
    let gain = |amount: i64| {
        shared.game_money(&member(), amount, 0);
        shared.money().balances("acc1").unwrap().unwrap().cash
    };
    limit("100");
    // Taking part in nothing: money as ever.
    assert_eq!(gain(500), 500);
    let event = stage.start().0.unwrap();
    assert_eq!(gain(5), 505, "running it alone is not taking part");
    shared.world(|world| {
        assert!(world.world_events.take_part(event, HOST, How::Near));
        assert!(!world.world_events.take_part(event, HOST, How::Hit), "once");
    });
    assert_eq!(gain(70), 575);
    assert_eq!(gain(70), 605, "cut to what is left");
    assert_eq!(gain(70), 605, "nothing is left");
    limit("0");
    assert_eq!(gain(1), 605);
}

#[test]
fn a_reward_counts_against_the_limit_until_the_resources_answer() {
    let mut stage = Stage::new();
    let shared = Arc::clone(&stage.shared);
    let event = stage.start().0.unwrap();
    shared.world(|world| assert!(world.world_events.take_part(event, HOST, How::Near)));
    let limit = i64::try_from(crate::world::events::DEFAULT_REWARD_LIMIT).unwrap();
    let ask = || shared.event_reward(HOST, limit).unwrap();
    let settle = |amount: i64, answer: Answer| {
        let proposal = Proposal {
            player: HOST.get(),
            account: "acc1".into(),
            change: Change::Add(Purse::Cash, amount),
            cause: Cause::Gain,
            event: Some(Gained { event, total: 0 }),
            fill_up: None,
        };
        shared.settle_money(proposal, answer).is_ok()
    };
    assert_eq!(ask().allowed, limit);
    assert_eq!(ask().allowed, 0, "the first still waits");
    assert!(!settle(limit, Answer::REFUSED));
    assert_eq!(ask().allowed, limit, "given back");
    assert!(settle(limit, Answer::SILENT));
    let reward = ask();
    assert_eq!((reward.total, reward.allowed), (limit, 0));
}
