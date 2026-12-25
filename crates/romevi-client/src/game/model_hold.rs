// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's requests for models, let go once nobody needs them. A [`ModelHold`] asks the
//! game for a model (`REQUEST_MODEL`) and counts as one of its holders from its first ask; when
//! the last holder of a model goes (dropped: its entity is made, its load given up, or what it was
//! for is gone), the model is let go at the end of the frame (`SET_MODEL_AS_NO_LONGER_NEEDED`,
//! [`let_go`]), unless another holder asked for it meanwhile. A model already loaded counts the
//! same, so one user's release never drops a model another still waits for.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use serde_json::json;

use crate::game::{Game, native};

/// How many holds each model has, and the models whose last hold went since the frame's end.
#[derive(Debug, Default)]
struct Holders {
    counts: BTreeMap<u64, u32>,
    gone: Vec<u64>,
}

impl Holders {
    const fn new() -> Self {
        Self {
            counts: BTreeMap::new(),
            gone: Vec::new(),
        }
    }

    fn hold(&mut self, model: u64) {
        *self.counts.entry(model).or_default() += 1;
    }

    /// One hold of `model` went: when it was the last, the model is to be let go.
    fn release(&mut self, model: u64) {
        let Some(count) = self.counts.get_mut(&model) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            self.counts.remove(&model);
            self.gone.push(model);
        }
    }

    /// The models to let go now: those whose last hold went and that nobody holds again, each
    /// once.
    fn take_gone(&mut self) -> Vec<u64> {
        let mut gone = std::mem::take(&mut self.gone);
        gone.retain(|model| !self.counts.contains_key(model));
        gone.sort_unstable();
        gone.dedup();
        gone
    }
}

static HOLDERS: Mutex<Holders> = Mutex::new(Holders::new());

fn with<T>(change: impl FnOnce(&mut Holders) -> T) -> T {
    change(&mut HOLDERS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// One user's request for a model: a holder of it from its first [`request`](Self::request) until
/// it is dropped.
#[derive(Debug)]
pub(crate) struct ModelHold {
    model: u64,
    held: bool,
}

impl ModelHold {
    /// A hold of `model` that has not asked for it yet.
    pub(crate) const fn new(model: u64) -> Self {
        Self { model, held: false }
    }

    pub(crate) fn model(&self) -> u64 {
        self.model
    }

    /// Ask the game for the model (once a frame while it is wanted): whether it has loaded.
    pub(crate) fn request(&mut self, game: &Game) -> bool {
        if !self.held {
            with(|holders| holders.hold(self.model));
            self.held = true;
        }
        let key = json!(self.model as i64);
        game.run(native!("REQUEST_MODEL"), &[key.clone(), json!(false)]);
        game.bool(native!("HAS_MODEL_LOADED"), &[key])
    }

    /// This hold, moved out (to the next step of what it is for); `self` holds nothing now.
    pub(crate) fn take(&mut self) -> Self {
        std::mem::replace(self, Self::new(self.model))
    }
}

impl Drop for ModelHold {
    fn drop(&mut self) {
        if self.held {
            with(|holders| holders.release(self.model));
        }
    }
}

/// Once a frame, at its end: let go of the models nobody holds any more.
pub(crate) fn let_go(game: &Game) {
    for model in with(Holders::take_gone) {
        game.run(
            native!("SET_MODEL_AS_NO_LONGER_NEEDED"),
            &[json!(model as i64)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: u64 = 0xA1;
    const PROP: u64 = 0xB2;

    #[test]
    fn a_model_is_let_go_when_its_last_holder_goes() {
        let mut holders = Holders::new();
        holders.hold(CAR);
        holders.hold(CAR);
        holders.release(CAR);
        assert!(holders.take_gone().is_empty(), "another still waits for it");
        holders.release(CAR);
        assert_eq!(holders.take_gone(), [CAR]);
        assert!(holders.take_gone().is_empty(), "let go once");
    }

    #[test]
    fn a_model_asked_for_again_before_the_frame_ends_is_kept() {
        let mut holders = Holders::new();
        holders.hold(PROP);
        holders.release(PROP);
        holders.hold(PROP);
        assert!(holders.take_gone().is_empty());
        holders.release(PROP);
        assert_eq!(holders.take_gone(), [PROP]);
    }

    #[test]
    fn each_model_is_counted_on_its_own() {
        let mut holders = Holders::new();
        holders.hold(CAR);
        holders.hold(PROP);
        holders.release(PROP);
        holders.release(PROP);
        assert_eq!(holders.take_gone(), [PROP], "an extra release is nothing");
        holders.release(CAR);
        assert_eq!(holders.take_gone(), [CAR]);
    }

    #[test]
    fn a_hold_that_never_asked_releases_nothing() {
        let hold = ModelHold::new(0xC3);
        drop(hold);
        assert!(with(|holders| !holders.gone.contains(&0xC3)));
    }

    #[test]
    fn a_hold_moved_on_keeps_its_count() {
        let mut first = ModelHold {
            model: 0xD4,
            held: true,
        };
        with(|holders| holders.hold(0xD4));
        let moved = first.take();
        drop(first);
        assert!(with(|holders| holders.counts.get(&0xD4) == Some(&1)));
        drop(moved);
        assert!(with(|holders| !holders.counts.contains_key(&0xD4)));
    }
}
