// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script render targets as the framework follows them: plain state, the time
//! passed in.
//!
//! A target is **asked** when the game makes it; a put on an entity of a claimed model (at the
//! claimed index) **confirms** it for that claim's DUI; the drawing **shows** it once a view of
//! its texture is made on the DUI's; it is **missed** (the game's own picture stays) when no view
//! is made within [`SHOW_WAIT`], or when another live target has the same size (the drawing
//! could not tell their textures apart). A put on any other entity, or none within
//! [`ASKED_LONGEST`], leaves it **unclaimed**: still counted, as its size is taken. It goes when
//! the game lets it go, and goes back to unclaimed when its entity or its claim does.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::platform::model_screen::{Claim, Target as Shared};

/// How long a confirmed target waits for the drawing to show it before it counts as missed.
pub(super) const SHOW_WAIT: Duration = Duration::from_secs(2);
/// How long a target waits for a put on an entity before it counts as nobody's.
pub(super) const ASKED_LONGEST: Duration = Duration::from_secs(10);
/// The most targets followed at once; past this the oldest unclaimed one is forgotten.
pub(super) const TARGETS_MOST: usize = 32;

/// Where a claimed target is: the DUI, the entity (as natives take it), its model and place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct On {
    pub(super) dui: u32,
    pub(super) entity: u128,
    pub(super) model: u64,
    pub(super) position: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum State {
    Asked,
    Unclaimed,
    Confirmed { on: On, since: Duration },
    Shown(On),
    Missed(On),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Target {
    pub(super) id: i32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) asked: Duration,
    pub(super) state: State,
}

impl Target {
    /// Where it is claimed, in any claimed state.
    pub(super) fn on(&self) -> Option<On> {
        match self.state {
            State::Confirmed { on, .. } | State::Shown(on) | State::Missed(on) => Some(on),
            State::Asked | State::Unclaimed => None,
        }
    }
}

/// What changed for the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Note {
    Confirmed(i32, On),
    Shown(i32, On),
    /// `ambiguous`: another live target had its size.
    Missed {
        id: i32,
        on: On,
        ambiguous: bool,
    },
}

/// The targets followed now.
#[derive(Default)]
pub(super) struct Targets {
    pub(super) live: Vec<Target>,
}

/// The claim `model` at target `index` comes under, if any.
pub(super) fn claimed(claims: &[Claim], model: u64, index: i32) -> Option<u32> {
    claims
        .iter()
        .find(|claim| {
            claim.models.contains(&model)
                && claim
                    .index
                    .is_none_or(|wanted| i64::from(wanted) == i64::from(index))
        })
        .map(|claim| claim.dui)
}

/// Whether `on`'s DUI is still claimed for its model.
fn still_claimed(claims: &[Claim], on: On) -> bool {
    claims
        .iter()
        .any(|claim| claim.dui == on.dui && claim.models.contains(&on.model))
}

impl Targets {
    /// The game made target `id` of this size.
    pub(super) fn asked(&mut self, id: i32, (width, height): (u32, u32), now: Duration) {
        self.live.retain(|target| target.id != id);
        if self.live.len() >= TARGETS_MOST
            && let Some(oldest) = self.live.iter().position(|target| target.on().is_none())
        {
            self.live.remove(oldest);
        }
        if self.live.len() < TARGETS_MOST {
            self.live.push(Target {
                id,
                width,
                height,
                asked: now,
                state: State::Asked,
            });
        }
    }

    /// Whether target `id` waits for a put: only then is its entity worth reading.
    pub(super) fn waits(&self, id: i32) -> bool {
        self.live
            .iter()
            .any(|target| target.id == id && target.state == State::Asked)
    }

    /// The game put target `id` on an entity; `on` is it when its model is claimed, none when not.
    pub(super) fn put(&mut self, id: i32, on: Option<On>, now: Duration) -> Option<Note> {
        let size_taken = |target: &Target, all: &[Target]| {
            all.iter().any(|other| {
                other.id != target.id
                    && (other.width, other.height) == (target.width, target.height)
            })
        };
        let all = self.live.clone();
        let target = self
            .live
            .iter_mut()
            .find(|target| target.id == id && target.state == State::Asked)?;
        let Some(on) = on else {
            target.state = State::Unclaimed;
            return None;
        };
        if size_taken(target, &all) {
            target.state = State::Missed(on);
            return Some(Note::Missed {
                id,
                on,
                ambiguous: true,
            });
        }
        target.state = State::Confirmed { on, since: now };
        Some(Note::Confirmed(id, on))
    }

    /// The game let target `id` go.
    pub(super) fn freed(&mut self, id: i32) {
        self.live.retain(|target| target.id != id);
    }

    /// One frame: the drawing's `shown` targets, which entities are still there, the claims as
    /// they are now. What changed.
    pub(super) fn step(
        &mut self,
        now: Duration,
        shown: &BTreeSet<i32>,
        alive: &dyn Fn(u128) -> bool,
        claims: &[Claim],
    ) -> Vec<Note> {
        let mut notes = Vec::new();
        for target in &mut self.live {
            if let Some(on) = target.on()
                && (!alive(on.entity) || !still_claimed(claims, on))
            {
                target.state = State::Unclaimed;
                continue;
            }
            match target.state {
                State::Asked if now.saturating_sub(target.asked) >= ASKED_LONGEST => {
                    target.state = State::Unclaimed;
                }
                State::Confirmed { on, .. } if shown.contains(&target.id) => {
                    target.state = State::Shown(on);
                    notes.push(Note::Shown(target.id, on));
                }
                State::Confirmed { on, since } if now.saturating_sub(since) >= SHOW_WAIT => {
                    target.state = State::Missed(on);
                    notes.push(Note::Missed {
                        id: target.id,
                        on,
                        ambiguous: false,
                    });
                }
                _ => {}
            }
        }
        notes
    }

    /// The live targets for the drawing: their sizes, and the DUI each shows while confirmed or
    /// shown.
    pub(super) fn shared(&self) -> Vec<Shared> {
        self.live
            .iter()
            .map(|target| Shared {
                id: target.id,
                width: target.width,
                height: target.height,
                swap: match target.state {
                    State::Confirmed { on, .. } | State::Shown(on) => Some(on.dui),
                    _ => None,
                },
                follow: matches!(
                    target.state,
                    State::Asked | State::Confirmed { .. } | State::Shown(_)
                ),
            })
            .collect()
    }
}
