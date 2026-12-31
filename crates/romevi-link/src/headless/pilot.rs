// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a headless player does, decided without a network or a clock: given the time and the
//! server's newest view it says the pose to send and what to ask; given an order it says the
//! answer. The time is an argument (from the bot's start), so tests run it step by step.

use super::body::Body;
use super::path::Path;
use super::route::{Circle, Place, TICK, distance, heading_of, toward};
use super::trigger::{Fire, Trigger};
use romevi_session::entity::{self, EntityId};
use romevi_session::order::Spawned;
use romevi_session::packet::ToServer;
use romevi_session::{Action, Order, PlayerId, Ride, Transform, Update, action};
use std::time::Duration;

/// How near a vehicle, in metres, a headless player asks for a seat in it (the server takes
/// asks from up to 10 m).
pub const SEAT_ASK_REACH: f32 = 3.0;
/// How long after a seat was refused (or an ask went unanswered) it is asked for again.
pub const SEAT_RETRY: Duration = Duration::from_secs(5);

/// What a headless player does.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Stand where it was put.
    Stand,
    /// Walk a loop that starts where it was put ([`Circle::through`]).
    Walk,
    /// Replay a recorded path over and over, where it was recorded or (`from_spawn`) moved so
    /// that it starts where the player was put.
    Path { path: Path, from_spawn: bool },
    /// Go to shared vehicle `entity` once a view lists it, and ask for `seat` in it.
    Seat { entity: EntityId, seat: i8 },
}

/// Where a headless player's ask for a seat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asking {
    /// Not asked yet, or free to ask again.
    Free,
    /// Asked at this time; waiting for the answer.
    Asked(Duration),
    /// Refused, or out again: not asked before this time.
    Rest(Duration),
}

/// One step's result: the pose to send and the packets to push first.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub pose: Transform,
    pub send: Vec<ToServer>,
}

/// A headless player's mind: its plan, where it was put, where it is, its seat, its body, and
/// whom it shoots at.
#[derive(Clone, Debug)]
pub struct Pilot {
    plan: Plan,
    home: Place,
    place: Place,
    /// When the plan's clock started: the first step, or the last spawn or teleport.
    since: Option<Duration>,
    /// The time of the last step.
    last: Option<Duration>,
    asking: Asking,
    /// The vehicle and seat it sits in, and the last ride it reported there.
    seated: Option<(EntityId, i8)>,
    ride: Option<Ride>,
    /// Its player id, once it has a seat on the server.
    me: Option<PlayerId>,
    body: Body,
    /// The model it is drawn with, once the server gave it a look; 0 before.
    model: u64,
    trigger: Option<Trigger>,
    /// What happened, for the bot's log; taken with [`Pilot::notes`].
    notes: Vec<String>,
}

impl Pilot {
    /// A headless player with `plan`, put at `start` until the server spawns it.
    pub fn new(plan: Plan, start: [f32; 3]) -> Self {
        let home = Place::standing(start, 0.0);
        Self {
            plan,
            home,
            place: home,
            since: None,
            last: None,
            asking: Asking::Free,
            seated: None,
            ride: None,
            me: None,
            body: Body::default(),
            model: 0,
            trigger: None,
            notes: Vec::new(),
        }
    }

    /// The same player, shooting as `fire` says once it has a weapon.
    pub fn shooting(self, fire: Fire) -> Self {
        Self {
            trigger: Some(Trigger::new(fire)),
            ..self
        }
    }

    /// It is player `me` on the server: orders about that player are about it.
    pub fn joined(&mut self, me: PlayerId) {
        self.me = Some(me);
    }

    /// Its health, 0 when dead.
    pub fn health(&self) -> u16 {
        self.body.health()
    }

    /// Its armour.
    pub fn armour(&self) -> f32 {
        self.body.armour()
    }

    /// The weapon in its hand; 0 for none.
    pub fn weapon(&self) -> u32 {
        self.body.weapon()
    }

    /// Where it is now.
    pub fn place(&self) -> Place {
        self.place
    }

    /// The vehicle and seat it sits in.
    pub fn seated(&self) -> Option<(EntityId, i8)> {
        self.seated
    }

    /// What happened since the last call, a line each.
    pub fn notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// An order from the server, heard at `now`: the answers to push.
    pub fn heard(&mut self, order: &Order, now: Duration) -> Vec<ToServer> {
        match order {
            Order::Spawn(spawn) => {
                let at = [spawn.x as f32, spawn.y as f32, spawn.z as f32];
                // The order counts radians, as a place does.
                self.put(Place::standing(at, spawn.heading as f32), now);
                self.body.spawned();
                self.notes.push(format!("spawned at {}", shown(at)));
                return vec![ToServer::Spawned(Spawned {
                    token: spawn.token.clone(),
                })];
            }
            Order::Teleport(teleport) => {
                let heading = teleport.heading.unwrap_or(self.place.heading);
                self.put(Place::standing(teleport.position, heading), now);
                self.notes
                    .push(format!("moved to {}", shown(teleport.position)));
            }
            Order::Seat(answer) => self.answered(answer, now),
            Order::SeatOrder(order) => self.ordered(order, now),
            Order::Look(look) => {
                self.model = look.model;
                self.notes.push(format!(
                    "wears {} pieces on model {:#018x}",
                    look.pieces.len(),
                    look.model
                ));
                return vec![made(look.token)];
            }
            Order::LookPreview(preview) => return vec![made(preview.token)],
            Order::Refused(refused) => {
                if let Some(trigger) = &mut self.trigger {
                    trigger.refused(refused.code, &mut self.notes);
                }
            }
            other => {
                self.struck(other);
                return self.body.heard(other, self.me, now, &mut self.notes);
            }
        }
        Vec::new()
    }

    /// A hit of its own that the server took.
    fn struck(&mut self, order: &Order) {
        let (Order::Damage(damage), Some(me)) = (order, self.me) else {
            return;
        };
        if damage.attacker != me.get() || damage.target == me.get() {
            return;
        }
        if let Some(trigger) = &mut self.trigger {
            trigger.taken();
        }
        self.notes.push(if damage.dead {
            format!("killed {}", damage.target)
        } else {
            format!("hit {}: {:.0} health left", damage.target, damage.health)
        });
    }

    /// Put where the server says: the plan starts again from there.
    fn put(&mut self, place: Place, now: Duration) {
        self.home = place;
        self.place = place;
        self.since = Some(now);
        (self.seated, self.ride, self.asking) = (None, None, Asking::Free);
    }

    /// The server's answer to a seat asked for.
    fn answered(&mut self, answer: &romevi_session::order::Seat, now: Duration) {
        let Some(entity) = EntityId::new(u64::from(answer.entity)) else {
            return;
        };
        if answer.granted {
            self.seated = Some((entity, answer.seat));
            self.asking = Asking::Free;
            self.notes
                .push(format!("sits in seat {} of vehicle {entity}", answer.seat));
        } else {
            self.asking = Asking::Rest(now + SEAT_RETRY);
            self.notes.push(format!(
                "seat {} of vehicle {entity} refused (code {}); asking again in {} s",
                answer.seat,
                answer.code,
                SEAT_RETRY.as_secs()
            ));
        }
    }

    /// A resource put it in a seat, or took it out.
    fn ordered(&mut self, order: &romevi_session::order::SeatOrder, now: Duration) {
        let Some(entity) = EntityId::new(u64::from(order.entity)) else {
            return;
        };
        match order.seat {
            Some(seat) => {
                self.seated = Some((entity, seat));
                self.notes
                    .push(format!("put in seat {seat} of vehicle {entity}"));
            }
            None => {
                (self.seated, self.ride) = (None, None);
                self.asking = Asking::Rest(now + SEAT_RETRY);
                self.notes.push(format!("taken out of vehicle {entity}"));
            }
        }
    }

    /// One step at `now` (from the bot's start), with the server's newest view: the pose to
    /// send and what to ask first.
    pub fn tick(&mut self, now: Duration, view: Option<&Update>) -> Turn {
        let step = self.last.map_or(TICK, |last| now.saturating_sub(last));
        self.last = Some(now);
        let mut send = Vec::from_iter(self.body.first_load(now));
        let since = self.since.get_or_insert(now);
        if self.body.held() {
            // The plan waits for as long as it cannot move.
            *since += step;
        }
        let elapsed = now.saturating_sub(*since);
        if let Some((entity, seat)) = self.seated {
            return Turn {
                pose: self.riding(entity, seat, view),
                send,
            };
        }
        if self.body.held() {
            self.place = Place::standing(self.place.position, self.place.heading);
            return self.on_foot(now, view, send);
        }
        let target = match &self.plan {
            Plan::Stand => self.home,
            Plan::Walk => Circle::through(self.home.position).at(elapsed),
            Plan::Path { path, from_spawn } => {
                let offset = if *from_spawn {
                    let (start, home) = (path.start(), self.home.position);
                    [home[0] - start[0], home[1] - start[1], home[2] - start[2]]
                } else {
                    [0.0; 3]
                };
                path.at(elapsed, offset)
            }
            Plan::Seat { entity, seat } => {
                let (entity, seat) = (*entity, *seat);
                match vehicle(view, entity) {
                    Some(vehicle) => {
                        let at = vehicle.body.position;
                        if distance(self.place.position, at) <= SEAT_ASK_REACH && self.may_ask(now)
                        {
                            self.asking = Asking::Asked(now);
                            send.push(ToServer::Seat {
                                entity: entity.get(),
                                seat,
                            });
                        }
                        Place::standing(at, self.place.heading)
                    }
                    None => self.home,
                }
            }
        };
        self.place = toward(self.place.position, &target, step);
        self.on_foot(now, view, send)
    }

    /// The step's result on foot: its pose where it stands now, aiming and shooting when it has
    /// whom to shoot at.
    fn on_foot(&mut self, now: Duration, view: Option<&Update>, mut send: Vec<ToServer>) -> Turn {
        let (place, from) = (self.place, self.place.position);
        let aim = match &mut self.trigger {
            Some(trigger) if !self.body.dead() => {
                trigger.step((&place, now), &mut self.body, view, &mut self.notes)
            }
            _ => None,
        };
        let (mut flags, mut at) = (0, None);
        if self.body.falls(now) {
            flags = action::RAGDOLL;
        }
        if let Some(aim) = aim {
            flags = action::AIMING;
            at = Some(aim.at);
            let line = std::array::from_fn(|axis| aim.at[axis] - from[axis]);
            self.place.heading = heading_of(line).unwrap_or(self.place.heading);
            if let Some(shot) = aim.shot {
                flags |= action::SHOOTING;
                send.push(shot);
            }
        }
        Turn {
            pose: self.fighting(self.pose_on_foot(), flags, at),
            send,
        }
    }

    /// `pose` with its health and weapon, doing what `flags` say besides and aiming at `aim`.
    fn fighting(&self, pose: Transform, flags: u16, aim: Option<[f32; 3]>) -> Transform {
        let mut motion = pose.action();
        motion.flags |= flags;
        if self.body.dead() {
            motion.flags |= action::DEAD;
        }
        pose.with_action(motion)
            .and_then(|pose| pose.with_combat(Some(self.body.combat(aim))))
            .unwrap_or(pose)
            .with_model(self.model)
    }

    /// Whether a seat may be asked for at `now`.
    fn may_ask(&self, now: Duration) -> bool {
        match self.asking {
            Asking::Free => true,
            Asking::Asked(at) => now >= at + SEAT_RETRY,
            Asking::Rest(until) => now >= until,
        }
    }

    /// Sitting in `seat` of `entity`: where the view has the vehicle (or the last ride, while
    /// it lists none).
    fn riding(&mut self, entity: EntityId, seat: i8, view: Option<&Update>) -> Transform {
        if let Some(vehicle) = vehicle(view, entity) {
            let body = vehicle.body;
            self.ride = Some(Ride {
                model: vehicle.model,
                seat,
                position: body.position,
                rotation: body.rotation,
                velocity: body.velocity,
            });
            self.place = Place {
                position: body.position,
                heading: body.heading().to_radians(),
                velocity: body.velocity,
                doing: Default::default(),
            };
        }
        let pose = self
            .pose_on_foot()
            .with_action(Action {
                velocity: self.place.velocity,
                gait: romevi_session::Gait::Still,
                flags: action::IN_VEHICLE,
            })
            .and_then(|pose| pose.with_ride(self.ride))
            .unwrap_or_else(|_| self.pose_on_foot());
        self.fighting(pose, 0, None)
    }

    /// The pose of its place on foot; where it was put if the place cannot be sent.
    fn pose_on_foot(&self) -> Transform {
        self.place
            .transform()
            .or_else(|| self.home.transform())
            .or_else(|| Transform::new([0.0; 3], 0.0).ok())
            .expect("the world's origin is a pose")
    }
}

/// Shared vehicle `entity` in `view`.
fn vehicle(view: Option<&Update>, entity: EntityId) -> Option<&entity::Shared> {
    view?
        .entities
        .iter()
        .find(|shared| shared.id == entity && shared.kind == entity::Kind::Vehicle)
}

/// The answer to the look order `token`: made, every piece of it.
fn made(token: u32) -> ToServer {
    ToServer::LookMade {
        token,
        made: true,
        missing: Vec::new(),
        heightless: false,
    }
}

/// A place for a log line.
fn shown(at: [f32; 3]) -> String {
    format!("({:.1}, {:.1}, {:.1})", at[0], at[1], at[2])
}
