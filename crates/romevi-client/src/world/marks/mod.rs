// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Blips and markers resources made (protocol 20). The server gives this game the ones its
//! player sees (`blipPut`, `blipMove`, `blipDrop`, `markerPut`, `markerDrop`, `marksClear`); the
//! session thread hands them over as they come ([`orders`]), and the game's frame makes, changes
//! and removes the game's own blips ([`blips`]) and markers ([`markers`]) to match ([`tick`]).
//! Nothing about them goes back to the server: who is inside a marker is the server's to judge.

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::{Order, PlayerId};

use crate::game::Game;

pub(crate) mod blips;
mod game;
mod glide;
pub(crate) mod markers;
#[cfg(test)]
mod tests;

/// What this game was given.
#[derive(Debug, Default)]
pub(crate) struct Marks {
    pub(crate) blips: blips::Blips,
    pub(crate) markers: markers::Markers,
}

impl Marks {
    /// One order from the server; others are not this feature's.
    pub(crate) fn take(&mut self, order: &Order) {
        match order {
            Order::BlipPut(put) => {
                tracing::info!(
                    "marks: {} blip(s) of {} given",
                    put.blips.len(),
                    put.resource
                );
                for blip in &put.blips {
                    if blip.position.iter().all(|v| v.is_finite()) && blip.scale.is_finite() {
                        self.blips.put(&put.resource, blip.clone());
                    }
                }
            }
            Order::BlipMove(moved) => {
                for (id, at) in &moved.blips {
                    self.blips.moved(*id, *at);
                }
            }
            Order::BlipDrop(gone) => gone.ids.iter().for_each(|id| self.blips.drop_blip(*id)),
            Order::MarkerPut(put) => {
                tracing::info!(
                    "marks: {} marker(s) of {} given",
                    put.markers.len(),
                    put.resource
                );
                for marker in &put.markers {
                    self.markers.put(&put.resource, marker.clone());
                }
            }
            Order::MarkerDrop(gone) => gone.ids.iter().for_each(|id| self.markers.drop_marker(*id)),
            Order::MarksClear(clear) => {
                let whose = clear.resource.as_deref().unwrap_or("every resource");
                tracing::info!("marks: the blips and markers of {whose} taken away");
                self.blips.clear(clear.resource.as_deref());
                self.markers.clear(clear.resource.as_deref());
            }
            _ => {}
        }
    }
}

static MARKS: Mutex<Option<Marks>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Marks) -> T) -> T {
    let mut marks = MARKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(marks.get_or_insert_with(Marks::default))
}

/// The server's orders, on the session thread: the blips' and markers' are kept for the frame.
pub(crate) fn orders(received: &[Order]) {
    let ours = received.iter().any(|order| {
        matches!(
            order,
            Order::BlipPut(_)
                | Order::BlipMove(_)
                | Order::BlipDrop(_)
                | Order::MarkerPut(_)
                | Order::MarkerDrop(_)
                | Order::MarksClear(_)
        )
    });
    if ours {
        with(|marks| received.iter().for_each(|order| marks.take(order)));
    }
}

/// The session started over: the game's blips and markers go at the next frame.
pub(crate) fn clear() {
    with(|marks| {
        marks.blips.clear(None);
        marks.markers.clear(None);
    });
}

/// Leaving the server for another (a switch): every blip and marker is removed from the game
/// now, out of the world.
pub(crate) fn leave(game: &Game) {
    clear();
    tick(game, None, false, None);
}

/// Whether a blip or a marker of a server is still given, or still in the game.
pub(crate) fn holds() -> bool {
    with(|marks| marks.blips.held() || marks.markers.held())
}

/// Once a frame: the game's blips and markers brought in line. Out of the world (`in_world`
/// false, or no position for the player) the game shows none.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>, in_world: bool, at: Option<[f32; 3]>) {
    let mut natives = game::GameMarks { game, me };
    with(|marks| {
        marks.blips.frame(&mut natives, in_world, Instant::now());
        marks.markers.frame(&mut natives, at.filter(|_| in_world));
    });
}
