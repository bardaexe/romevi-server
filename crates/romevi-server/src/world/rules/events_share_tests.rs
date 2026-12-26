// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a street event brings into the shared world: taken or refused, kept by its host while
//! the event runs, and what becomes of it after.
use std::time::Duration;

use romevi_session::entity::{Detail, EntityId, Kind, Task};
use romevi_session::order::EventEntities;
use romevi_session::packet::{Ambient, Appearance, MAX_EVENT_PROPOSALS};
use romevi_session::plate::Plate;
use romevi_session::{DRIVER, Order};

use super::events_tests::{
    AWAY, BESIDE, CAR_CRASH, HERE, PLACE, Stage, id, member, settings, told_end,
};
use crate::config::EventZone;
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::{Origin, Refusal};
use crate::world::events::{EndReason, LOOK_EVERY, OWNER, of};

const PED_MODEL: u64 = 0xBEEF;
const CAR_MODEL: u64 = 0xC0F_FEE;
const BAG_MODEL: u64 = 0xBA6;

#[test]
fn people_and_vehicles_of_models_no_game_s_streets_have_are_refused_when_the_owner_says_so() {
    let (mut stage, event) = Stage::hosting();
    for account in ["ann", "bob", "cid"] {
        stage.world.known_models.see(PED_MODEL, account);
    }
    stage.settings.models.check = Check::Refuse;
    let made = [ped(1, 24.0), car(2, 30.0), bag(3, 26.0)];
    let answer = stage.share_told(event, &made, &[]).0.unwrap();
    let taken: Vec<u32> = answer.accepted.iter().map(|(asked, _)| *asked).collect();
    assert_eq!(taken, [1, 3]);
    assert_eq!(answer.refused, [(2, Refusal::Model as u32)]);
}

fn ped(reference: u32, x: f32) -> Ambient {
    Ambient {
        reference,
        kind: Kind::Ped.code(),
        model: PED_MODEL,
        position: [x, 10.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    }
}

fn car(reference: u32, x: f32) -> Ambient {
    Ambient {
        kind: Kind::Vehicle.code(),
        model: CAR_MODEL,
        engine: 1000.0,
        body: 1000.0,
        ..ped(reference, x)
    }
}

fn bag(reference: u32, x: f32) -> Ambient {
    Ambient {
        kind: Kind::Object.code(),
        model: BAG_MODEL,
        ..ped(reference, x)
    }
}

impl Stage {
    /// Player 1 at [`HERE`] hosts an event, player 2 beside them: the event's id.
    fn hosting() -> (Self, u32) {
        let mut stage = Self::new(&[(1, HERE), (2, BESIDE)]);
        stage.round();
        let event = stage.start(1, CAR_CRASH, PLACE).event.unwrap();
        (stage, event)
    }

    fn share_told(
        &mut self,
        event: u32,
        entities: &[Ambient],
        claims: &[u32],
    ) -> (Option<EventEntities>, Decisions) {
        let (settings, moment) = (self.settings, self.moment());
        let shared = (event, entities, claims);
        let decisions = self
            .world
            .event_shared(&member(1), shared, &settings, moment)
            .unwrap();
        let answer = decisions.orders.iter().find_map(|(_, order)| match order {
            Order::EventEntities(answer) => Some(answer.clone()),
            _ => None,
        });
        (answer, decisions)
    }

    /// The host shares `entities`: their shared ids, all taken.
    fn share(&mut self, event: u32, entities: &[Ambient]) -> Vec<EntityId> {
        let answer = self.share_told(event, entities, &[]).0.unwrap();
        assert_eq!(answer.refused, []);
        answer
            .accepted
            .iter()
            .map(|(_, entity)| EntityId::new(u64::from(*entity)).unwrap())
            .collect()
    }

    fn refusals(&mut self, event: u32, entities: &[Ambient]) -> Vec<(u32, u32)> {
        self.share_told(event, entities, &[]).0.unwrap().refused
    }

    fn simulator(&self, entity: EntityId) -> Option<u64> {
        let simulator = self.world.entities.get(entity)?.simulator?;
        Some(simulator.get())
    }

    fn end(&mut self, event: u32) -> Decisions {
        let moment = self.moment();
        let mut decisions = Decisions::default();
        assert!(
            self.world
                .end_event(event, EndReason::Cancelled, moment, &mut decisions)
        );
        decisions
    }
}

#[test]
fn what_the_script_makes_is_the_event_s_and_its_host_s() {
    let (mut stage, event) = Stage::hosting();
    let driver = Ambient {
        seat: Some((7, DRIVER)),
        ..ped(8, 20.0)
    };
    // The driver is named before the car: the car is settled first all the same.
    let ids = stage.share(event, &[driver, car(7, 20.0), bag(9, 22.0)]);
    assert_eq!(ids.len(), 3);
    assert_eq!(of(&stage.world.entities, event).count(), 3);
    for entity in &ids {
        assert_eq!(stage.simulator(*entity), Some(1));
        assert_eq!(stage.world.entities.get(*entity).unwrap().bucket, 0);
    }
    let car = stage.world.entities.get(ids[0]).unwrap();
    assert_eq!(car.kind, Kind::Vehicle);
    assert_eq!(
        car.driver().map(|holder| holder.get()),
        Some(u64::from(ids[1].get()))
    );
    // The host goes far from it, and another player stands right there: it stays the host's.
    stage.move_to(1, [310.0, 10.0, 0.0]);
    stage.move_to(2, [21.0, 10.0, 0.0]);
    for _ in 0..3 {
        stage.round();
    }
    assert!(ids.iter().all(|entity| stage.simulator(*entity) == Some(1)));
}

#[test]
fn an_event_s_car_keeps_its_plate_and_dirt() {
    let (mut stage, event) = Stage::hosting();
    let car = Ambient {
        appearance: Appearance {
            plate: Some("AB 123".into()),
            dirt: Some(0.5),
            ..Appearance::default()
        },
        ..car(7, 20.0)
    };
    let ids = stage.share(event, &[car]);
    let kept = stage.world.entities.get(ids[0]).unwrap();
    let detail = kept.detail.vehicle_detail();
    assert_eq!(detail.plate, Plate::new("AB 123").ok());
    assert!(detail.dirt.is_some());
}

#[test]
fn each_reason_refuses_what_it_should() {
    let (mut stage, event) = Stage::hosting();
    let refused = |why: Refusal| vec![(1, why as u32)];
    assert_eq!(
        stage.refusals(event, &[ped(1, 200.0)]),
        refused(Refusal::TooFar)
    );
    let nothing = Ambient {
        model: 0,
        ..ped(1, 12.0)
    };
    assert_eq!(stage.refusals(event, &[nothing]), refused(Refusal::State));
    let nowhere = Ambient {
        seat: Some((99, 0)),
        ..ped(1, 12.0)
    };
    assert_eq!(stage.refusals(event, &[nowhere]), refused(Refusal::Seat));
    // Not this game's event.
    assert_eq!(
        stage.refusals(event + 1, &[ped(1, 12.0)]),
        refused(Refusal::NotYours)
    );
    // The same car of the map, brought by another player already.
    let place = car(1, 30.0);
    let body = romevi_session::entity::Body {
        position: place.position,
        rotation: place.rotation,
        velocity: place.velocity,
        engine: place.engine,
        body: place.body,
        flags: 0,
        doors: 0,
        inputs: Default::default(),
    };
    stage
        .world
        .entities
        .create(Kind::Vehicle, CAR_MODEL, &body, Origin::Street(id(2)))
        .unwrap();
    assert_eq!(stage.refusals(event, &[place]), refused(Refusal::Duplicate));
    // Two of the event's own of one model may stand together.
    stage.share(event, &[bag(1, 12.0), bag(2, 12.5)]);
    // As many as the owner lets one hold.
    stage.settings = settings(|rules| rules.entities = 3);
    let answer = stage
        .share_told(event, &[bag(1, 13.0), bag(2, 14.0)], &[])
        .0
        .unwrap();
    assert_eq!(
        (answer.accepted.len(), answer.refused),
        (1, vec![(2, Refusal::Limit as u32)])
    );
    // More than one report may carry is no report.
    let many = vec![bag(1, 12.0); MAX_EVENT_PROPOSALS + 1];
    let (settings, moment) = (stage.settings, stage.moment());
    let sent = stage
        .world
        .event_shared(&member(1), (event, &many, &[]), &settings, moment);
    assert!(sent.is_err());
}

#[test]
fn when_it_ends_people_and_cars_join_the_streets_and_things_go() {
    let (mut stage, event) = Stage::hosting();
    let ids = stage.share(event, &[car(1, 20.0), ped(2, 24.0), bag(3, 26.0)]);
    let (car, walker, bag) = (ids[0], ids[1], ids[2]);
    let before = stage.world.entities.get(walker).unwrap().body;
    stage.end(event);
    assert!(stage.world.entities.get(bag).is_none());
    for entity in [car, walker] {
        let entity = stage.world.entities.get(entity).unwrap();
        assert!(entity.ambient() && entity.event().is_none());
        assert_eq!(
            entity.simulator,
            Some(id(1)),
            "nobody takes it over at once"
        );
    }
    let walker = stage.world.entities.get(walker).unwrap();
    assert_eq!(walker.body, before, "it stays where it is");
    assert!(matches!(&walker.detail, Detail::Ped(ped) if ped.task == Task::Wander));
}

#[test]
fn the_host_gone_the_next_game_takes_them_where_they_are() {
    let (mut stage, event) = Stage::hosting();
    let ids = stage.share(event, &[ped(1, 24.0), bag(2, 26.0)]);
    let before = stage.world.entities.get(ids[0]).unwrap().body;
    stage.world.remove(id(1));
    stage.round();
    stage.round();
    assert_eq!(stage.running(), 0);
    assert_eq!(stage.simulator(ids[0]), Some(2));
    assert_eq!(stage.world.entities.get(ids[0]).unwrap().body, before);
    assert!(stage.world.entities.get(ids[1]).is_none());
}

#[test]
fn what_the_script_removes_is_gone_for_everyone() {
    let (mut stage, event) = Stage::hosting();
    let ids = stage.share(event, &[ped(1, 24.0), ped(2, 30.0)]);
    let now = stage.now;
    // Only its host's word counts.
    stage
        .world
        .lost_entity(&member(2), ids[0].get(), now, Check::Refuse)
        .unwrap();
    assert!(stage.world.entities.get(ids[0]).is_some());
    stage
        .world
        .lost_entity(&member(1), ids[0].get(), now, Check::Refuse)
        .unwrap();
    assert!(stage.world.entities.get(ids[0]).is_none());
    assert!(stage.world.entities.get(ids[1]).is_some());
}

#[test]
fn a_street_car_the_script_takes_over_is_the_event_s_until_it_ends() {
    let (mut stage, event) = Stage::hosting();
    let place = car(1, 40.0);
    let body = romevi_session::entity::Body {
        position: place.position,
        rotation: place.rotation,
        velocity: place.velocity,
        engine: place.engine,
        body: place.body,
        flags: 0,
        doors: 0,
        inputs: Default::default(),
    };
    let entities = &mut stage.world.entities;
    let mut make = |origin: Origin| {
        entities
            .create(Kind::Vehicle, CAR_MODEL, &body, origin)
            .unwrap()
    };
    let street = make(Origin::Street(id(2)));
    let made = make(Origin::Resource("garage".into()));
    entities.hand(street, Some(id(2)));
    entities.hand(made, Some(id(2)));
    stage.share_told(event, &[], &[street.get(), made.get()]);
    assert_eq!(stage.simulator(street), Some(1));
    assert_eq!(
        stage.simulator(made),
        Some(2),
        "a resource's is never claimed"
    );
    assert_eq!(
        stage.world.entities.get(street).unwrap().event(),
        Some(event)
    );
    stage.end(event);
    assert!(stage.world.entities.get(street).unwrap().ambient());
}

#[test]
fn a_player_at_the_wheel_takes_the_car_but_not_from_its_host() {
    for (player, still_the_event_s) in [(2, false), (1, true)] {
        let (mut stage, event) = Stage::hosting();
        let car = stage.share(event, &[car(1, 12.0)])[0];
        let at = stage.world.entities.get(car).unwrap().position();
        let now = stage.now;
        stage
            .world
            .entities
            .sit(id(player), car, DRIVER, Some(at), true, now)
            .unwrap();
        let entity = stage.world.entities.get(car).unwrap();
        assert_eq!(entity.event().is_some(), still_the_event_s);
        assert_eq!(entity.simulator, Some(id(player)));
    }
}

#[test]
fn people_get_in_and_out_as_the_host_says() {
    let (mut stage, event) = Stage::hosting();
    let ids = stage.share(event, &[car(1, 20.0), ped(2, 22.0), ped(3, 60.0)]);
    let (car, near, far) = (ids[0].get(), ids[1], ids[2]);
    let moment = stage.moment();
    let mut say = |who: u64, seats: &[(u32, u32, i8)]| {
        stage
            .world
            .event_seated(&member(who), event, seats, moment)
            .unwrap();
        let driver = stage.world.entities.get(ids[0]).unwrap().driver();
        driver.map(|holder| holder.get())
    };
    assert_eq!(say(2, &[(near.get(), car, DRIVER)]), None, "not the host");
    assert_eq!(say(1, &[(far.get(), car, DRIVER)]), None, "too far from it");
    let sits = Some(u64::from(near.get()));
    assert_eq!(say(1, &[(near.get(), car, DRIVER)]), sits);
    assert_eq!(say(1, &[(near.get(), 0, 0)]), None);
}

#[test]
fn an_entity_in_a_free_zone_ends_the_event() {
    let zone = EventZone {
        name: "market".into(),
        centre: [80.0, 10.0, 0.0],
        radius: 20.0,
    };
    // One made there.
    let (mut stage, event) = Stage::hosting();
    stage.world.event_zones.add(OWNER, zone.clone());
    let (answer, told) = stage.share_told(event, &[ped(1, 70.0)], &[]);
    assert_eq!(answer.unwrap().accepted, []);
    assert_eq!(told_end(&told, 1).as_deref(), Some("zone"));
    // One that was there when the zone came.
    let (mut stage, event) = Stage::hosting();
    stage.share(event, &[ped(1, 70.0)]);
    stage.world.event_zones.add(OWNER, zone);
    assert_eq!(told_end(&stage.round(), 1).as_deref(), Some("zone"));
}

#[test]
fn what_a_running_event_holds_never_ages() {
    let (mut stage, event) = Stage::hosting();
    let ids = stage.share(event, &[ped(1, 24.0), car(2, 30.0)]);
    stage.move_to(1, AWAY);
    stage.move_to(2, AWAY);
    stage.round_without(None, Duration::from_secs(30));
    stage.round_without(None, LOOK_EVERY);
    assert!(
        ids.iter()
            .all(|entity| stage.world.entities.get(*entity).is_some())
    );
}
