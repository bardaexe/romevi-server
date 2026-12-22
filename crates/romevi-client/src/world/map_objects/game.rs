// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map objects' look in the game: the scene read from the object pool and changed with the
//! game's own natives, and the log line of what the looks did.

use std::time::{Duration, Instant};

use romevi_game::map_objects::{self, OBJECT, Seen};
use romevi_game::pools::Untrusted;
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::{Game, native};

use super::orders::STATE;
use super::watch::{Counts, NEAR, Scene};

/// Fragment indexes tried on an object to break: more than the objects in question have; the
/// native refuses an index past the last child (`+0x4C20460`).
const FRAGMENT_INDEXES: i64 = 96;
/// `BREAK_ENTITY_GLASS`'s radius, its push (straight down) and its force.
const GLASS_RADIUS: f32 = 3.0;
const GLASS_DOWN: [f32; 3] = [0.0, 0.0, -1.0];
const GLASS_FORCE: f32 = 1000.0;
/// `BREAK_ENTITY_GLASS`'s last two arguments: no glass type, and the break kept.
const GLASS_TYPE: i64 = 0;
const GLASS_KEPT: bool = true;
/// How often the log says what the looks did, while anything happened.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// The log's state: the longest look since the last line, when it was written, and the last
/// reason the object pool was not trusted.
#[derive(Default)]
pub(crate) struct Log {
    longest: Duration,
    written: Option<Instant>,
    refused: Option<Untrusted>,
}

fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

/// The scene in the game, around the player.
struct InGame<'a> {
    game: &'a Game<'a>,
    at: [f32; 3],
    refused: &'a mut Option<Untrusted>,
}

impl InGame<'_> {
    /// The object as natives take it: its script value, made only here, for an object a state
    /// is given to.
    fn object(&self, seen: &Seen) -> Option<Value> {
        // SAFETY: from the objects' frame step, inside the framework's script scope on the game's
        // main thread; `seen` is live (this frame's look found it in the pool).
        let value =
            unsafe { romevi_game::hooks::entity_value(self.game.image(), seen.address, OBJECT) }?;
        Some(crate::game::entity(value))
    }
}

impl Scene for InGame<'_> {
    fn near(&mut self) -> Option<Vec<Seen>> {
        let image = self.game.image();
        if !map_objects::supported(image) {
            return None;
        }
        match map_objects::near(image, map_objects::table(image.base), self.at, NEAR) {
            Ok(seen) => {
                if self.refused.take().is_some() {
                    tracing::info!("map objects: the object pool is trusted again");
                }
                Some(seen)
            }
            // A pool read while the game changed it: read again next time.
            Err(Untrusted::Changed) => None,
            Err(why) => {
                if *self.refused != Some(why) {
                    tracing::warn!(
                        "map objects: the object pool is not trusted, so nothing is shared: {why}"
                    );
                }
                *self.refused = Some(why);
                None
            }
        }
    }

    fn model(&mut self, archetype: u64) -> Option<u64> {
        map_objects::model_key(self.game.image(), archetype)
    }

    fn give(&mut self, seen: &Seen, bits: u8) {
        let Some(object) = self.object(seen) else {
            return;
        };
        let game = self.game;
        romevi_game::hooks::ordered(|| {
            if bits & map_objects::state::BROKEN != 0 {
                for index in 0..FRAGMENT_INDEXES {
                    game.run(
                        native!("_DAMAGE_OBJECT_FRAGMENT_BY_INDEX"),
                        &[object.clone(), json!(index)],
                    );
                }
                game.run(
                    native!("BREAK_ENTITY_GLASS"),
                    &[
                        object.clone(),
                        vector(seen.position),
                        json!(GLASS_RADIUS),
                        vector(GLASS_DOWN),
                        json!(GLASS_FORCE),
                        json!(GLASS_TYPE),
                        json!(GLASS_KEPT),
                    ],
                );
            }
            if bits & map_objects::state::LOOTED != 0 {
                game.run(
                    native!("_SET_ENTITY_FULLY_LOOTED"),
                    &[object.clone(), json!(true)],
                );
            }
        });
    }

    fn restore(&mut self, seen: &Seen) {
        let Some(object) = self.object(seen) else {
            return;
        };
        let game = self.game;
        romevi_game::hooks::ordered(|| {
            game.run(
                native!("FIX_OBJECT_FRAGMENT"),
                std::slice::from_ref(&object),
            );
            game.run(
                native!("_SET_ENTITY_FULLY_LOOTED"),
                &[object.clone(), json!(false)],
            );
        });
    }
}

/// Once a frame, at the end of the objects' step while the player is in the server's world:
/// the server's word taken, and a look when one is due.
pub(crate) fn tick(game: &Game, reading: Option<&Reading>) {
    let Some(reading) = reading else {
        return;
    };
    let Ok(mut guard) = STATE.lock() else {
        return;
    };
    let state = &mut *guard;
    if state.clear {
        state.watch.clear();
        state.clear = false;
    }
    let now = Instant::now();
    let inbox = std::mem::take(&mut state.inbox);
    state.watch.want(&inbox, now);
    let mut scene = InGame {
        game,
        at: reading.position,
        refused: &mut state.log.refused,
    };
    let started = Instant::now();
    if state.watch.look(&mut scene, reading.position, now) {
        state.log.longest = state.log.longest.max(started.elapsed());
    }
    write_log(&mut state.watch.counts, &mut state.log, now);
}

/// Leaving the server for another (a switch): the objects near the player that were broken or
/// looted on it are whole again, and its word is forgotten.
pub(crate) fn leave(game: &Game) {
    super::orders::clear();
    let reading = crate::game::local::read(game);
    let Ok(mut guard) = STATE.lock() else {
        return;
    };
    let state = &mut *guard;
    if let Some(reading) = reading {
        let mut scene = InGame {
            game,
            at: reading.position,
            refused: &mut state.log.refused,
        };
        state.watch.give_back(&mut scene);
    }
    state.watch.clear();
    state.clear = false;
}

/// The line of what the looks did, once a [`LOG_EVERY`] while anything happened.
fn write_log(counts: &mut Counts, log: &mut Log, now: Instant) {
    let since = *log.written.get_or_insert(now);
    if now.saturating_duration_since(since) < LOG_EVERY {
        return;
    }
    log.written = Some(now);
    let happened =
        counts.reported + counts.given + counts.already + counts.gave_up + counts.older > 0;
    if happened {
        tracing::info!(
            "map objects: looked at {}, reported {}, given {}, already {}, gave up {}, older kept back {}, longest look {} ms",
            counts.looked,
            counts.reported,
            counts.given,
            counts.already,
            counts.gave_up,
            counts.older,
            log.longest.as_millis()
        );
    }
    *counts = Counts::default();
    log.longest = Duration::ZERO;
}
