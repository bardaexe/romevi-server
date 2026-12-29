// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shared entities as a game shows them: each one's bodies as the views had them, and where
//! it is drawn between two of them.

use std::collections::VecDeque;

use super::catch_up::{CatchUp, put_there};
use super::curve::body_at;
use super::delay::{Delay, VEHICLE_LEAD};
use super::{MS_PER_SECOND, RESTING, Remotes, add, apart, far, speed, timing};
use crate::PlayerId;
use crate::entity::{Body, EntityId, Kind, Shared};

/// Something just given to this game is taken for moved by a script when it is farther from where it was
/// drawn than this many times the way it goes at its speed...
const GAP_OF_SPEED: f32 = 1.5;
/// ...and this much, in metres.
const GAP_AT_REST: f32 = 0.25;
/// Milliseconds in a second.
const MILLISECONDS: f64 = 1000.0;
/// An entity whose body before the newest is older than this, in milliseconds, is drawn where the
/// newest has it at once.
const LONGEST_CATCH_UP: f64 = 500.0;

pub(super) struct EntityTrack {
    /// The newest state, as the newest view has it.
    latest: Shared,
    /// The bodies that changed, on the server's clock.
    pub(super) bodies: VecDeque<(f64, Body)>,
    /// Its own delay, as a player's.
    delay: Delay,
    /// Where it is drawn going over to where a late body says it is.
    catch_up: CatchUp,
    /// The server's time of the newest view that had it.
    heard: f64,
    /// The generation that gave it to its simulator, and the server's time of the first view that said so.
    handed: (u32, f64),
}

impl EntityTrack {
    /// Entity `entity`, first seen in the view made at `at`.
    fn new(entity: &Shared, at: f64) -> Self {
        let lead = if entity.kind == Kind::Vehicle {
            VEHICLE_LEAD
        } else {
            0.0
        };
        Self {
            latest: entity.clone(),
            bodies: VecDeque::new(),
            delay: Delay::ahead(lead),
            catch_up: CatchUp::default(),
            heard: at,
            handed: (entity.generation, at),
        }
    }

    /// The server's time it is drawn at, at this game's `local` milliseconds, with the server's
    /// clock `offset` ahead.
    pub(super) fn render(&self, local: f64, offset: f64) -> f64 {
        local + offset - self.delay.at(local)
    }

    pub(super) fn delay(&self) -> &Delay {
        &self.delay
    }

    /// Where it is drawn then.
    fn drawn(&self, local: f64, offset: f64) -> Option<Body> {
        let body = body_at(
            &self.bodies,
            self.render(local, offset),
            self.latest.kind == Kind::Vehicle,
        )?;
        Some(Body {
            position: self.catch_up.place(body.position, local),
            ..body
        })
    }

    /// The newest view's `entity`, made at `at`, which came `late` milliseconds later than the
    /// fastest would, at this game's `local`. `offsets`: the server's clock over this game's
    /// before this view and with it.
    fn take(&mut self, (at, entity): (f64, &Shared), late: f64, local: f64, offsets: (f64, f64)) {
        if self.latest.simulator != entity.simulator {
            self.handed = (entity.generation, at);
        }
        let before = self.drawn(local, offsets.0);
        let anew = self.latest.generation != entity.generation;
        self.latest = entity.clone();
        self.catch_up = CatchUp::default();
        let when = self.add(at, entity.body, anew);
        if let Some((when, last)) = when {
            let velocity = entity.body.velocity;
            self.delay.arrived(when, at + late - when, velocity, local);
            // What was put somewhere is there, and what was not heard of for long (this game
            // simulated it itself) was not drawn from here.
            let goes_on = last.is_some_and(|last| at - last <= LONGEST_CATCH_UP);
            if goes_on && let Some((before, after)) = before.zip(self.drawn(local, offsets.1)) {
                self.catch_up = CatchUp::between(before.position, after.position, local);
            }
        }
        self.heard = at;
    }

    /// Add `body`, which a view made at `at` has, to the bodies when it changed: the time it was
    /// taken, and that of the body before it, none when it was put there from somewhere else.
    /// `anew`: the server gave it a new generation with it.
    fn add(&mut self, at: f64, body: Body, anew: bool) -> Option<(f64, Option<f64>)> {
        let last = self.bodies.back().copied();
        let put = last.is_some_and(|(taken, last)| {
            let seconds = ((at - taken) / MS_PER_SECOND) as f32;
            let place = |body: &Body| (body.position, body.velocity);
            put_there(place(&last), place(&body), seconds)
        });
        // A new generation may put it somewhere else at once (a teleport, a new simulator
        // starting from the server's state): its history is not blended into that.
        if anew && last.is_some_and(|(_, last)| far(last.position, body.position)) {
            self.bodies.clear();
        }
        let when = last.filter(|_| !anew && !put).map_or(at, |(taken, last)| {
            let went = apart(last.position, body.position);
            timing::taken(
                at,
                taken,
                went,
                [speed(last.velocity), speed(body.velocity)],
            )
        });
        let resting = |body: &Body| speed(body.velocity) < RESTING;
        add(&mut self.bodies, (when, body), self.heard, resting)
            .then(|| (when, last.filter(|_| !put).map(|(taken, _)| taken)))
    }

    /// The body of what this game simulates itself: as the newest view has it. Only when it was just given
    /// to this game, which until `render` (the server's time this game draws at) catches up has `drawn` it
    /// a little behind, it goes on from the place and the turn it was drawn at, or it would leap forward by
    /// what it goes in that time. A gap its speed does not explain is a script's move: that counts at once.
    fn own(&self, render: f64, drawn: &Body) -> Body {
        let newest = self.latest.body;
        let (generation, at) = self.handed;
        if self.latest.generation != generation || render >= at {
            return newest;
        }
        if !on_its_way(&newest, drawn, self.heard - render) {
            return newest;
        }
        Body {
            position: drawn.position,
            rotation: drawn.rotation,
            ..newest
        }
    }
}

impl Remotes {
    /// The entities of the newest view, which the server made at `at`.
    pub(super) fn take_entities(
        &mut self,
        at: f64,
        entities: &[Shared],
        (late, local, offsets): (f64, f64, (f64, f64)),
    ) {
        self.entities
            .retain(|id, _| entities.iter().any(|entity| entity.id == *id));
        for entity in entities {
            self.entities
                .entry(entity.id)
                .or_insert_with(|| EntityTrack::new(entity, at))
                .take((at, entity), late, local, offsets);
        }
    }

    /// The entities this game knows of, each where it is drawn now; what is decided about them
    /// (simulator, seats) as the newest view has it. One that `me`, this game's player, simulates is not
    /// drawn from the views: it is as the newest view has it, so that a change the server makes to it is
    /// there together with the generation that orders it. A little late, the game would take up the state
    /// from before the change and report the change as done. What `me` was just given goes on from where it
    /// was drawn ([`EntityTrack::own`]).
    pub fn entities(&self, local: f64, me: Option<PlayerId>) -> Vec<Shared> {
        self.entities
            .values()
            .map(|track| {
                let own = me.is_some() && track.latest.simulator == me;
                let body = self
                    .offset
                    .and_then(|offset| {
                        let drawn = track.drawn(local, offset)?;
                        Some(if own {
                            track.own(track.render(local, offset), &drawn)
                        } else {
                            drawn
                        })
                    })
                    .unwrap_or(track.latest.body);
                Shared {
                    body,
                    ..track.latest.clone()
                }
            })
            .collect()
    }

    /// The moment this game shows each entity it knows of at, as the server counts milliseconds:
    /// what a report of a shot at it names.
    pub fn entities_shown_at(&self, local: f64) -> impl Iterator<Item = (EntityId, u32)> + '_ {
        self.entities.iter().filter_map(move |(id, track)| {
            Some((*id, self.wrapped(track.render(local, self.offset?))?))
        })
    }

    /// The newest state of entity `id`, not interpolated.
    pub fn entity(&self, id: EntityId) -> Option<&Shared> {
        self.entities.get(&id).map(|track| &track.latest)
    }
}

/// Whether the speed of something explains the gap between where it is (`newest`) and where it was or is
/// drawn, `late` milliseconds behind: it is on its way, and no script moved it.
pub fn on_its_way(newest: &Body, drawn: &Body, late: f64) -> bool {
    let fastest = speed(newest.velocity).max(speed(drawn.velocity));
    let went = fastest * (late / MILLISECONDS) as f32;
    apart(newest.position, drawn.position) <= went * GAP_OF_SPEED + GAP_AT_REST
}
