// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shared entities as a game shows them: each one's bodies as the views had them, and where
//! it is drawn between two of them.

use std::collections::VecDeque;

use super::curve::body_at;
use super::{RESTING, Remotes, add, apart, far, speed};
use crate::PlayerId;
use crate::entity::{Body, EntityId, Shared};

/// Something just given to this game is taken for moved by a script when it is farther from where it was
/// drawn than this many times the way it goes at its speed...
const GAP_OF_SPEED: f32 = 1.5;
/// ...and this much, in metres.
const GAP_AT_REST: f32 = 0.25;
/// Milliseconds in a second.
const MILLISECONDS: f64 = 1000.0;

pub(super) struct EntityTrack {
    /// The newest state, as the newest view has it.
    latest: Shared,
    /// The bodies that changed, on the server's clock.
    bodies: VecDeque<(f64, Body)>,
    /// The server's time of the newest view that had it.
    heard: f64,
    /// The generation that gave it to its simulator, and the server's time of the first view that said so.
    handed: (u32, f64),
}

impl EntityTrack {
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
    pub(super) fn take_entities(&mut self, at: f64, entities: &[Shared]) {
        self.entities
            .retain(|id, _| entities.iter().any(|entity| entity.id == *id));
        for entity in entities {
            let track = self
                .entities
                .entry(entity.id)
                .or_insert_with(|| EntityTrack {
                    latest: entity.clone(),
                    bodies: VecDeque::new(),
                    heard: at,
                    handed: (entity.generation, at),
                });
            if track.latest.simulator != entity.simulator {
                track.handed = (entity.generation, at);
            }
            // A new generation may put it somewhere else at once (a teleport, a new simulator
            // starting from the server's state): its history is not blended into that.
            if track.latest.generation != entity.generation
                && track
                    .bodies
                    .back()
                    .is_some_and(|(_, body)| far(body.position, entity.body.position))
            {
                track.bodies.clear();
            }
            track.latest = entity.clone();
            let resting = |body: &Body| speed(body.velocity) < RESTING;
            add(&mut track.bodies, (at, entity.body), track.heard, resting);
            track.heard = at;
        }
    }

    /// The entities this game knows of, each where it is drawn now; what is decided about them
    /// (simulator, seats) as the newest view has it. One that `me`, this game's player, simulates is not
    /// drawn from the views: it is as the newest view has it, so that a change the server makes to it is
    /// there together with the generation that orders it. A little late, the game would take up the state
    /// from before the change and report the change as done. What `me` was just given goes on from where it
    /// was drawn ([`EntityTrack::own`]).
    pub fn entities(&self, local: f64, me: Option<PlayerId>) -> Vec<Shared> {
        let render = self.render_time(local);
        self.entities
            .values()
            .map(|track| {
                let own = me.is_some() && track.latest.simulator == me;
                let body = render
                    .and_then(|render| {
                        let drawn = body_at(&track.bodies, render)?;
                        Some(if own {
                            track.own(render, &drawn)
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
