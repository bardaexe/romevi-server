// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's requests for models, let go once nobody needs them. A [`ModelHold`] asks the
//! game for a model (`REQUEST_MODEL`) and counts as one of its holders from its first ask; when
//! the last holder of a model goes (dropped: its entity is made, its load given up, or what it was
//! for is gone), the model is let go at the end of the frame (`SET_MODEL_AS_NO_LONGER_NEEDED`,
//! [`let_go`]), unless another holder asked for it meanwhile. A model already loaded counts the
//! same, so one user's release never drops a model another still waits for.
//!
//! Resources' natives run on the framework's own script, for which the game counts one request a
//! model. So a model a resource asked for with `REQUEST_MODEL` is held for it too ([`note`]),
//! until it lets it go or stops ([`forget`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::game::{Game, native};

/// `REQUEST_MODEL`'s id.
const REQUEST: u64 = 0x9DB9_03CF_05D7_01C5;
/// `SET_MODEL_AS_NO_LONGER_NEEDED`'s id.
const LET_GO: u64 = 0xD742_B065_B526_9106;
/// The most models held for one resource: one that asks for ever more keeps no more.
const MOST_A_RESOURCE: usize = 1024;

/// How many holds each model has, the models each resource asked for, and the models whose last
/// hold went since the frame's end.
#[derive(Debug, Default)]
struct Holders {
    counts: BTreeMap<u64, u32>,
    resources: BTreeMap<String, BTreeSet<u64>>,
    gone: Vec<u64>,
}

impl Holders {
    const fn new() -> Self {
        Self {
            counts: BTreeMap::new(),
            resources: BTreeMap::new(),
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

    /// `resource` asked for `model` itself, or let it go: the game was told either way.
    fn note(&mut self, resource: &str, model: u64, asked: bool) {
        if asked {
            let models = self.resources.entry(resource.to_owned()).or_default();
            if models.len() < MOST_A_RESOURCE {
                models.insert(model);
            }
        } else if let Some(models) = self.resources.get_mut(resource) {
            models.remove(&model);
        }
    }

    /// `resource` (every resource, for none) stopped: the models it still asked for are to be
    /// let go.
    fn forget(&mut self, resource: Option<&str>) {
        let left = match resource {
            Some(resource) => self.resources.remove(resource).unwrap_or_default(),
            None => std::mem::take(&mut self.resources)
                .into_values()
                .flatten()
                .collect(),
        };
        self.gone.extend(left);
    }

    /// The models to let go now: those whose last hold went and that nobody holds again, each
    /// once.
    fn take_gone(&mut self) -> Vec<u64> {
        let mut gone = std::mem::take(&mut self.gone);
        gone.retain(|model| {
            !self.counts.contains_key(model)
                && !self.resources.values().any(|models| models.contains(model))
        });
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

/// `resource` ran `native` with `args`, and the game took it: a model asked for is held for the
/// resource, one it let go is not.
pub(crate) fn note(resource: &str, native: &romevi_natives::Native, args: &[Value]) {
    let asked = match native.hash {
        REQUEST => true,
        LET_GO => false,
        _ => return,
    };
    let model = romevi_natives::prepare(native, args)
        .ok()
        .and_then(|wire| model_of(wire.first()?));
    if let Some(model) = model {
        with(|holders| holders.note(resource, model, asked));
    }
}

/// The model key a prepared argument gives, its 64 bits whole.
fn model_of(argument: &Value) -> Option<u64> {
    argument
        .as_u64()
        .or_else(|| argument.as_i64().map(|key| key as u64))
}

/// `resource` stopped (every resource, for none): what it still asked for is let go at the
/// frame's end.
pub(crate) fn forget(resource: Option<&str>) {
    with(|holders| holders.forget(resource));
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
    fn a_model_a_resource_asked_for_stays_until_it_lets_it_go_or_stops() {
        let mut holders = Holders::new();
        holders.note("garage", CAR, true);
        holders.hold(CAR);
        holders.release(CAR);
        assert!(holders.take_gone().is_empty(), "the resource waits for it");
        // The resource's own call lets it go in the game.
        holders.note("garage", CAR, false);
        assert!(holders.take_gone().is_empty());
        holders.note("garage", CAR, true);
        holders.note("doors", CAR, true);
        holders.note("doors", PROP, true);
        holders.forget(Some("garage"));
        assert!(holders.take_gone().is_empty(), "another resource has it");
        holders.forget(None);
        assert_eq!(holders.take_gone(), [CAR, PROP]);
    }

    #[test]
    fn a_resource_s_call_names_its_model_by_key_or_name() {
        let native = |hash| romevi_natives::table().by_hash(hash).expect("in the table");
        assert_eq!(native(REQUEST).name, "REQUEST_MODEL");
        assert_eq!(native(LET_GO).name, "SET_MODEL_AS_NO_LONGER_NEEDED");
        let key = romevi_natives::model_key("a_test_model");
        for given in [json!("a_test_model"), json!(key as i64)] {
            let args = [given, json!(false)];
            let wire = romevi_natives::prepare(native(REQUEST), &args).unwrap();
            assert_eq!(model_of(&wire[0]), Some(key), "{wire:?}");
        }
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
