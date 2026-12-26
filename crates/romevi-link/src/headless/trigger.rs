// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless player's shots at another player: aimed at where the server's view has them, with
//! the weapon in its hand, and claimed as a game claims a hit. The server judges each one as it
//! judges any player's.

use super::body::Body;
use super::route::{Place, distance};
use romevi_session::packet::{Hit, ToServer};
use romevi_session::{PlayerId, Update, action};
use std::time::Duration;

/// A target nearer than this, in metres, gives no line to shoot along: the shot goes straight ahead.
const MIN_LINE: f32 = 0.1;

/// Whom a headless player shoots at, and how often.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fire {
    pub target: PlayerId,
    pub every: Duration,
}

/// Why it does not shoot now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Unarmed,
    Empty,
    Unseen,
    TargetDead,
}

impl Waits {
    const fn words(self) -> &'static str {
        match self {
            Self::Unarmed => "it has no weapon (your resource gives it one)",
            Self::Empty => "its weapon has no rounds left",
            Self::Unseen => "it does not see them",
            Self::TargetDead => "they are dead",
        }
    }
}

/// One step's aim, and the shot when one is due.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Aim {
    pub(super) at: [f32; 3],
    pub(super) shot: Option<ToServer>,
}

/// The finger on the trigger.
#[derive(Clone, Debug)]
pub(super) struct Trigger {
    fire: Fire,
    /// Not before this time.
    next: Duration,
    /// The last pull's number: 1 to 255, and again.
    pull: u8,
    /// Why it waits, once said.
    waits: Option<Waits>,
    /// It said that it shoots, since it last waited.
    shoots: bool,
    /// The last refusal said, so that each kind is said once in a row.
    refused: Option<u32>,
}

impl Trigger {
    pub(super) fn new(fire: Fire) -> Self {
        Self {
            fire,
            next: Duration::ZERO,
            pull: 0,
            waits: None,
            shoots: false,
            refused: None,
        }
    }

    /// Where the target is, or why there is nothing to shoot at.
    fn target(&self, body: &Body, view: Option<&Update>) -> Result<[f32; 3], Waits> {
        if body.weapon() == 0 {
            return Err(Waits::Unarmed);
        }
        let pose = view
            .and_then(|view| {
                let listed = |(id, _): &&(PlayerId, _)| *id == self.fire.target;
                view.players.iter().find(listed)?.1
            })
            .ok_or(Waits::Unseen)?;
        if pose.action().has(action::DEAD) || pose.combat().is_some_and(|fight| fight.health == 0) {
            return Err(Waits::TargetDead);
        }
        if body.loaded() == 0 {
            return Err(Waits::Empty);
        }
        Ok(pose.position())
    }

    /// One step at `now`, standing at `place`: where it aims, and the shot when one is due.
    pub(super) fn step(
        &mut self,
        (place, now): (&Place, Duration),
        body: &mut Body,
        view: Option<&Update>,
        notes: &mut Vec<String>,
    ) -> Option<Aim> {
        let target = self.fire.target.get();
        let at = match self.target(body, view) {
            Ok(at) => at,
            Err(why) => {
                self.shoots = false;
                if self.waits.replace(why) != Some(why) {
                    notes.push(format!(
                        "does not shoot at player {target}: {}",
                        why.words()
                    ));
                }
                return None;
            }
        };
        self.waits = None;
        if !std::mem::replace(&mut self.shoots, true) {
            notes.push(format!("shoots at player {target}"));
        }
        if now < self.next {
            return Some(Aim { at, shot: None });
        }
        let from = place.position;
        let length = distance(from, at);
        let direction = if length < MIN_LINE {
            [-place.heading.sin(), place.heading.cos(), 0.0]
        } else {
            std::array::from_fn(|axis| (at[axis] - from[axis]) / length)
        };
        self.next = now + self.fire.every;
        self.pull = self.pull.checked_add(1).unwrap_or(1);
        let weapon = body.weapon();
        body.fire();
        let shot = ToServer::Shot {
            seen: view.map_or(0, |view| view.time),
            weapon,
            origin: from,
            direction,
            hit: Some(Hit {
                target,
                point: at,
                bone: 0,
            }),
            shooter: None,
            pull: self.pull,
        };
        Some(Aim {
            at,
            shot: Some(shot),
        })
    }

    /// The server refused a hit, with `code`.
    pub(super) fn refused(&mut self, code: u32, notes: &mut Vec<String>) {
        if self.refused.replace(code) != Some(code) {
            notes.push(format!("the server refuses its hits (code {code})"));
        }
    }

    /// The server took a hit on the target.
    pub(super) fn taken(&mut self) {
        self.refused = None;
    }
}
