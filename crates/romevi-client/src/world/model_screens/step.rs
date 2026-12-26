// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The model screens' frame: the game's events taken in, the claims matched, the targets and
//! screens handed on, what changed in the log.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::render_targets::{self, Event};
use romevi_session::packet::{ModelScreen, ModelScreens, ToServer};

use super::follow::{self, Note, On, Targets, claimed};
use super::game::Look;
use super::used::{Change, Up, Visits};
use crate::game::Game;
use crate::platform::model_screen;
use crate::platform::settings;

/// The most reports kept for the server between two of its sends.
const MOST_REPORTS: usize = 8;

/// The targets followed, the visit to a used screen, and when this game run's clock started.
struct Followed {
    targets: Targets,
    visits: Visits,
    /// The held actions that went down this frame.
    presses: Vec<u32>,
    /// What the server is to be told.
    outbox: Vec<ToServer>,
    started: Instant,
    /// Events the queue dropped, as last logged.
    dropped: u32,
}

static FOLLOWED: Mutex<Option<Followed>> = Mutex::new(None);

/// The targets forgotten (a switch).
pub(super) fn forget() {
    *FOLLOWED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// What the server is to be told: the visits that opened, go on and closed.
pub(crate) fn requests() -> Vec<ToServer> {
    let mut slot = FOLLOWED.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_mut()
        .map(|followed| std::mem::take(&mut followed.outbox))
        .unwrap_or_default()
}

/// One frame: the game's events read and matched, the visit followed, the targets and screens
/// handed on. `player`: where the local player stands.
pub(crate) fn tick(game: &Game, player: Option<[f32; 3]>) {
    if !model_screen::supported() {
        return;
    }
    let claims = model_screen::claims();
    let trace = settings::screens_trace();
    render_targets::listen(trace || !claims.is_empty());
    let mut slot = FOLLOWED.lock().unwrap_or_else(|e| e.into_inner());
    let followed = slot.get_or_insert_with(|| Followed {
        targets: Targets::default(),
        visits: Visits::default(),
        presses: Vec::new(),
        outbox: Vec::new(),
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
    visit(game, followed, &claims, now, player);
    model_screen::set_targets(followed.targets.shared());
    model_screen::set_screens(screens(followed));
}

/// The used claim's target shown now, if any: the one being visited (`visited`) before another.
fn used_up(targets: &Targets, claims: &[model_screen::Claim], visited: Option<i32>) -> Option<Up> {
    let mut shown = targets.live.iter().filter_map(|target| {
        let follow::State::Shown(on) = target.state else {
            return None;
        };
        let claim = claims
            .iter()
            .find(|claim| claim.dui == on.dui && claim.used)?;
        Some(Up {
            target: target.id,
            dui: on.dui,
            resource: claim.resource.clone(),
            model: on.model,
            position: on.position,
        })
    });
    let first = shown.next()?;
    let is_visited = |up: &Up| Some(up.target) == visited;
    if is_visited(&first) {
        return Some(first);
    }
    Some(shown.find(is_visited).unwrap_or(first))
}

/// The visit followed: the server told when it opens and closes, the claim's actions held and
/// their presses kept while it is open.
fn visit(
    game: &dyn Look,
    followed: &mut Followed,
    claims: &[model_screen::Claim],
    now: Duration,
    player: Option<[f32; 3]>,
) {
    let up = used_up(&followed.targets, claims, followed.visits.target());
    if let Some(change) = followed.visits.step(now, up, player) {
        report(followed, change);
    }
    followed.presses.clear();
    let Some(open) = followed.visits.open() else {
        return;
    };
    if !followed.visits.holds(model_screen::input_blocked()) {
        return;
    }
    let delivers = followed.visits.delivers(now);
    let held = claims
        .iter()
        .find(|claim| claim.dui == open.up.dui)
        .map(|claim| claim.hold.clone())
        .unwrap_or_default();
    for action in held {
        if game.take_action(action) && delivers {
            followed.presses.push(action);
        }
    }
}

/// A visit that opened, goes on or closed, for the server; the first and the last for the log.
fn report(followed: &mut Followed, change: Change) {
    let (up, on, news) = match change {
        Change::Opened(up) => (up, true, Some("uses")),
        Change::Still(up) => (up, true, None),
        Change::Closed(up) => (up, false, Some("left")),
    };
    if let Some(news) = news {
        tracing::info!(
            "model screens: the player {news} the screen on a {:#x} (DUI {})",
            up.model,
            up.dui
        );
    }
    if followed.outbox.len() < MOST_REPORTS {
        followed.outbox.push(ToServer::ScreenUsed {
            resource: up.resource,
            model: up.model,
            position: up.position,
            on,
        });
    }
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
fn screens(followed: &Followed) -> ModelScreens {
    let visiting = followed.visits.open().map(|visit| visit.up.target);
    let up = followed
        .targets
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
                used: visiting == Some(target.id),
                presses: if visiting == Some(target.id) {
                    followed.presses.clone()
                } else {
                    Vec::new()
                },
            })
        })
        .collect();
    ModelScreens {
        supported: true,
        up,
    }
}
