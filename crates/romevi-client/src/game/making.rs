// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Making an entity in this game step by step (its model loaded, its creation run, seen done),
//! for the stand-ins and the shared entities' copies, and what of each making was told in the log.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use romevi_game::spawn::{Creation, Progress};
use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;

use crate::game::model_hold::ModelHold;
use crate::game::{Game, native};

/// The story player's model: the stand-in of a player whose model did not load.
pub(crate) const FALLBACK_MODEL: u64 = 0x6B13_B6B4_3F95_9856;

/// Frames a model may take to load before the fallback is used.
pub(crate) const LOAD_FRAMES: u32 = 300;

/// Frames before a failed creation is tried again.
pub(crate) const RETRY_FRAMES: u32 = 300;

/// Creations started in one frame.
const STARTS_PER_FRAME: usize = 1;

/// How many of a kind may wait in the game's creation set (room for 100) before further
/// creations of that kind are held: they stay queued here until the game has made more.
pub(crate) const PENDING_SET_HEADROOM: u32 = 80;

/// An entity being made, or made. Its model is held while it loads and while it is created
/// ([`ModelHold`]), and let go once it is made or its making is given up.
pub(crate) enum Body {
    Loading {
        model: u64,
        frames: u32,
        hold: ModelHold,
    },
    Creating(
        Creation,
        #[allow(
            dead_code,
            reason = "kept for its drop: the model stays held until the creation is done"
        )]
        ModelHold,
    ),
    Live(u128),
    /// Failed; tried again after these frames.
    Resting(u32),
}

impl Body {
    /// Loading `model`, from its first frame.
    pub(crate) fn loading(model: u64) -> Self {
        Self::Loading {
            model,
            frames: 0,
            hold: ModelHold::new(model),
        }
    }

    pub(crate) fn live(&self) -> Option<u128> {
        match self {
            Self::Live(guid) => Some(*guid),
            _ => None,
        }
    }

    /// Whether the entity is being made: its model loading or its creation running. The game
    /// may already have an entity for it that is not the framework's yet.
    pub(crate) fn making(&self) -> bool {
        matches!(self, Self::Loading { .. } | Self::Creating(..))
    }

    /// Whether its making failed, and it waits to be tried again.
    pub(crate) fn failed(&self) -> bool {
        matches!(self, Self::Resting(frames) if *frames > 0)
    }
}

/// A shared entity's copy, as [`lost`] looks at it: its id, the generation the views carry, and
/// whether this game simulates it.
pub(crate) type Shown = (EntityId, u32, bool);

/// Look at the copy `body` of a shared entity (`shown`): whether its entity is gone from the
/// game (the game removed it), so that the caller makes it again. When this game simulates it
/// and it is gone, or could not be made, the server is told (`entity.lost` in `outgoing`), once
/// a generation (`told`): another game takes it over.
pub(crate) fn lost(
    game: &Game,
    body: &Body,
    shown: Shown,
    told: &mut BTreeMap<EntityId, u32>,
    outgoing: &mut Vec<ToServer>,
) -> bool {
    let (id, generation, simulating) = shown;
    let vanished = body.live().is_some_and(|guid| {
        !game.bool(
            native!("DOES_ENTITY_EXIST"),
            std::slice::from_ref(&crate::game::entity(guid)),
        )
    });
    if must_tell(
        simulating,
        vanished || body.failed(),
        told.get(&id).copied(),
        generation,
    ) {
        told.insert(id, generation);
        outgoing.push(ToServer::Lost { entity: id.get() });
        tracing::info!(
            "shared entity {}: gone from this game, which simulated it; another game takes it over",
            id.get()
        );
    }
    vanished
}

/// Whether the server is told that a copy is lost: this game simulates it, it is `gone`, and the
/// server was not told for this `generation` yet (`told`: the generation it was last told for).
pub(crate) fn must_tell(simulating: bool, gone: bool, told: Option<u32>, generation: u32) -> bool {
    simulating && gone && told != Some(generation)
}

/// What has been said in the log of a body's making, so each is said once per entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Told {
    Started,
    Unloaded,
    Failed,
    Live,
    /// Made, and its value names no live entity.
    Invalid,
}

/// The entities whose making was told, and what of it. Bounded: when full it starts over (a
/// line may then be said again).
static TOLD: Mutex<BTreeSet<(String, Told)>> = Mutex::new(BTreeSet::new());

const TOLD_KEPT: usize = 8192;

/// Whether `told` of `what` is to be said now: the first time only.
pub(crate) fn first(what: &str, told: Told) -> bool {
    let Ok(mut said) = TOLD.lock() else {
        return false;
    };
    if said.len() >= TOLD_KEPT {
        said.clear();
    }
    said.insert((what.to_owned(), told))
}

/// Step a body: load its model, create it, see it done. `starts` counts this frame's
/// creations. `vehicle` makes a vehicle instead of a ped. `what` names it in the log (`shared
/// ped 70001`, `stand-in of player 3`): when its making starts, when its model has not loaded
/// after the wait, when it fails and when it is there, each once.
pub(crate) fn step(
    game: &Game,
    body: &mut Body,
    at: [f32; 3],
    heading: f32,
    vehicle: bool,
    starts: &mut usize,
    what: &dyn Fn() -> String,
) {
    let tell = |told: Told| {
        let what = what();
        first(&what, told).then_some(what)
    };
    match body {
        Body::Loading {
            model,
            frames,
            hold,
        } => {
            // A streamed model whose files are not live yet is not asked of the game.
            if crate::assets::waiting(*model) {
                return;
            }
            if hold.request(game) {
                let sets = || romevi_game::entities::pending::pending(game.image());
                if !may_start(*starts, vehicle, sets) {
                    return;
                }
                *starts += 1;
                // The hold goes on into the creation: the model stays loaded until it is done.
                let hold = hold.take();
                *body = start(game, *model, (at, heading), vehicle, hold, &tell);
            } else {
                *frames += 1;
                if let Some(next) = not_loaded(*model, *frames, vehicle, &tell) {
                    *body = next;
                }
            }
        }
        Body::Creating(creation, _) => {
            // Made or failed: the hold goes with the creation, and the model is let go.
            if let Some(next) = poll(game, creation, &tell) {
                *body = next;
            }
        }
        Body::Resting(frames) => {
            *frames = frames.saturating_sub(1);
            if *frames == 0 {
                // The model is asked for again by the caller.
                *body = Body::Resting(0);
            }
        }
        Body::Live(_) => {}
    }
}

/// Whether one more creation may start this frame: fewer than [`STARTS_PER_FRAME`] started, and
/// the game's set of that kind (read through `sets`, only then) below [`PENDING_SET_HEADROOM`].
/// A set that cannot be read holds nothing.
fn may_start(
    starts: usize,
    vehicle: bool,
    sets: impl FnOnce() -> Option<[romevi_game::entities::pending::Pending; 3]>,
) -> bool {
    use romevi_game::entities::pending::{Kind, waiting};
    if starts >= STARTS_PER_FRAME {
        return false;
    }
    let kind = if vehicle { Kind::Vehicles } else { Kind::Peds };
    sets()
        .and_then(|sets| waiting(&sets, kind))
        .is_none_or(|count| count < PENDING_SET_HEADROOM)
}

/// A body's creation started, its model loaded: creating, or resting when it could not start.
fn start(
    game: &Game,
    model: u64,
    (at, heading): ([f32; 3], f32),
    vehicle: bool,
    hold: ModelHold,
    tell: &dyn Fn(Told) -> Option<String>,
) -> Body {
    if let Some(what) = tell(Told::Started) {
        tracing::info!(
            "{what}: making it (model {model:016X}) at [{:.1}, {:.1}, {:.1}]",
            at[0],
            at[1],
            at[2]
        );
    }
    // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
    let started = unsafe {
        if vehicle {
            Creation::vehicle(game.image(), model, at, heading)
        } else {
            Creation::ped(game.image(), model, at, heading)
        }
    };
    match started {
        Ok(creation) => Body::Creating(creation, hold),
        Err(error) => {
            failed(tell, &error);
            Body::Resting(RETRY_FRAMES)
        }
    }
}

/// A model not loaded after `frames`: past the wait, the story player's model for a ped, a
/// rest for a vehicle (or a ped already on it); `None` while it may still load.
fn not_loaded(
    model: u64,
    frames: u32,
    vehicle: bool,
    tell: &dyn Fn(Told) -> Option<String>,
) -> Option<Body> {
    if frames > LOAD_FRAMES && model != FALLBACK_MODEL && !vehicle {
        if let Some(what) = tell(Told::Unloaded) {
            tracing::info!(
                "{what}: model {model:016X} did not load in {LOAD_FRAMES} frames; \
                 the story player's is used instead"
            );
        }
        Some(Body::loading(FALLBACK_MODEL))
    } else if frames > LOAD_FRAMES {
        if let Some(what) = tell(Told::Unloaded) {
            tracing::info!(
                "{what}: model {model:016X} did not load in {LOAD_FRAMES} frames; \
                 asked again in {RETRY_FRAMES} frames"
            );
        }
        Some(Body::Resting(RETRY_FRAMES))
    } else {
        None
    }
}

/// A creation looked at: live when done, resting when it failed, `None` while it runs.
fn poll(
    game: &Game,
    creation: &mut Creation,
    tell: &dyn Fn(Told) -> Option<String>,
) -> Option<Body> {
    // SAFETY: as above.
    match unsafe { creation.poll(game.image()) } {
        Progress::Waiting => None,
        Progress::Done(guid) => {
            if let Some(what) = tell(Told::Live) {
                tracing::info!("{what}: it is in the game ({guid:032X})");
            }
            Some(Body::Live(guid))
        }
        Progress::Failed(error) => {
            failed(tell, &error);
            Some(Body::Resting(RETRY_FRAMES))
        }
    }
}

/// A making failed: said as a warning the first time for this entity, then tried again.
fn failed(tell: &dyn Fn(Told) -> Option<String>, error: &romevi_game::spawn::Failed) {
    if let Some(what) = tell(Told::Failed) {
        tracing::warn!(
            "{what} could not be made: {error}; tried again every {RETRY_FRAMES} frames"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_of_an_entity_s_making_is_told_once() {
        let what = "shared ped 4000000123 (test)";
        assert!(first(what, Told::Started));
        assert!(!first(what, Told::Started), "a retry is not told again");
        assert!(first(what, Told::Unloaded));
        assert!(first(what, Told::Live));
        assert!(!first(what, Told::Live));
        // Another entity has its own.
        assert!(first("shared ped 4000000124 (test)", Told::Started));
    }

    #[test]
    fn a_kind_whose_creation_set_is_nearly_full_waits() {
        use romevi_game::entities::pending::{Kind, Pending};
        let sets = |peds: u32, vehicles: u32| {
            let set = |kind, count| Pending {
                kind,
                count,
                capacity: 100,
            };
            move || {
                Some([
                    set(Kind::Objects, 0),
                    set(Kind::Peds, peds),
                    set(Kind::Vehicles, vehicles),
                ])
            }
        };
        assert!(may_start(0, true, sets(0, PENDING_SET_HEADROOM - 1)));
        assert!(
            !may_start(0, true, sets(0, PENDING_SET_HEADROOM)),
            "vehicles held"
        );
        assert!(
            may_start(0, false, sets(0, PENDING_SET_HEADROOM)),
            "peds go on"
        );
        assert!(!may_start(0, false, sets(PENDING_SET_HEADROOM, 0)));
        assert!(may_start(0, true, || None), "no reading holds nothing");
        assert!(
            !may_start(STARTS_PER_FRAME, true, || panic!("not read")),
            "this frame's start made"
        );
    }

    #[test]
    fn a_lost_copy_is_told_once_a_generation_and_only_by_its_simulator() {
        assert!(must_tell(true, true, None, 3));
        assert!(!must_tell(true, true, Some(3), 3), "told already");
        assert!(
            must_tell(true, true, Some(3), 4),
            "a new generation is told again"
        );
        assert!(
            !must_tell(false, true, None, 3),
            "another game simulates it"
        );
        assert!(!must_tell(true, false, None, 3), "it is there");
        assert!(Body::Resting(5).failed() && !Body::Resting(0).failed());
        assert!(!Body::Live(1).failed());
    }
}
