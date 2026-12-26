// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The model screens' frame: the game's events taken in, the claims matched, the targets and
//! screens handed on, what changed in the log.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::render_targets::{self, Event};
use romevi_session::packet::{ModelScreen, ModelScreens};

use super::follow::{self, Note, On, Targets, claimed};
use super::game::Look;
use crate::game::Game;
use crate::platform::model_screen;
use crate::platform::settings;

/// The targets followed, and when this game run's clock started.
struct Followed {
    targets: Targets,
    started: Instant,
    /// Events the queue dropped, as last logged.
    dropped: u32,
}

static FOLLOWED: Mutex<Option<Followed>> = Mutex::new(None);

/// The targets forgotten (a switch).
pub(super) fn forget() {
    *FOLLOWED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// One frame: the game's events read and matched, the targets and screens handed on.
pub(crate) fn tick(game: &Game) {
    if !model_screen::supported() {
        return;
    }
    let claims = model_screen::claims();
    let trace = settings::screens_trace();
    render_targets::listen(trace || !claims.is_empty());
    let mut slot = FOLLOWED.lock().unwrap_or_else(|e| e.into_inner());
    let followed = slot.get_or_insert_with(|| Followed {
        targets: Targets::default(),
        started: Instant::now(),
        dropped: 0,
    });
    let now = followed.started.elapsed();
    for event in render_targets::drain() {
        if let Some(note) = take(game, &mut followed.targets, &claims, event, now, trace) {
            log(note);
        }
    }
    let shown = model_screen::shown();
    for note in followed
        .targets
        .step(now, &shown, &|entity| game.alive(entity), &claims)
    {
        log(note);
    }
    let dropped = render_targets::dropped();
    if dropped != followed.dropped {
        tracing::warn!(
            "model screens: the game said more than was kept ({dropped} dropped so far)"
        );
        followed.dropped = dropped;
    }
    model_screen::set_targets(followed.targets.shared());
    model_screen::set_screens(screens(&followed.targets));
}

/// One event taken into `targets`; what changed.
fn take(
    game: &dyn Look,
    targets: &mut Targets,
    claims: &[model_screen::Claim],
    event: Event,
    now: Duration,
    trace: bool,
) -> Option<Note> {
    if trace {
        tracing::info!("model screens: {event:x?}");
    }
    match event {
        Event::Asked {
            id, width, height, ..
        } => {
            targets.asked(id, (width, height), now);
            None
        }
        Event::Put {
            entity, index, id, ..
        } => {
            if !targets.waits(id) && !trace {
                return None;
            }
            let look = game.model_and_place(entity);
            if trace {
                tracing::info!("model screens: target {id} is on a model {look:x?}");
            }
            let on = look.and_then(|(model, position)| {
                claimed(claims, model, index).map(|dui| On {
                    dui,
                    entity,
                    model,
                    position,
                })
            });
            targets.put(id, on, now)
        }
        Event::Freed { id } => {
            targets.freed(id);
            None
        }
    }
}

/// What changed, in the log.
fn log(note: Note) {
    match note {
        Note::Confirmed(id, on) => tracing::info!(
            "model screens: target {id} is on a {:#x} for DUI {}",
            on.model,
            on.dui
        ),
        Note::Shown(id, on) => tracing::info!("model screens: target {id} shows DUI {}", on.dui),
        Note::Missed { id, on, ambiguous } => tracing::warn!(
            "model screens: target {id} on a {:#x} keeps the game's picture ({})",
            on.model,
            if ambiguous {
                "another target of its size is live"
            } else {
                "no view of its texture was made in time"
            }
        ),
    }
}

/// The screens up now, for the in-game functions.
fn screens(targets: &Targets) -> ModelScreens {
    let up = targets
        .live
        .iter()
        .filter_map(|target| {
            let on = target.on()?;
            Some(ModelScreen {
                dui: on.dui,
                entity: format!("{:032X}", on.entity),
                model: on.model,
                position: on.position,
                shown: matches!(target.state, follow::State::Shown(_)),
            })
        })
        .collect();
    ModelScreens {
        supported: true,
        up,
    }
}
