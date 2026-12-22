// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resources' in-game functions may do to the player they run for, read from their
//! text, and which of them run in which game.
use std::collections::{BTreeMap, BTreeSet};

use romevi_guard_api::facts::effect;
use romevi_natives::effects::{Effects, in_source};
use romevi_session::packet::Function;

/// The anti-cheat's bits of a native's effects. The first bits of both are the same.
pub(crate) fn told(effects: Effects) -> u32 {
    match effects == Effects::ALL {
        true => effect::ALL,
        false => u32::from(effects.0),
    }
}

/// An in-game function: what its own text does, and the words that may name other functions.
struct Known {
    effects: Effects,
    words: BTreeSet<String>,
    names: Vec<String>,
}

/// The functions of the running resources, and their runs.
#[derive(Default)]
pub(crate) struct Functions {
    /// By resource, then by the function's hash.
    known: BTreeMap<String, BTreeMap<String, Known>>,
    /// By player and the run's number: whose it is.
    runs: BTreeMap<(u64, u64), String>,
}

impl Functions {
    /// `resource` has `function`. Told of every player's copy: only the first is read.
    pub(crate) fn define(&mut self, resource: &str, function: &Function) {
        let known = match self.known.get_mut(resource) {
            Some(known) => known,
            None => self.known.entry(resource.to_owned()).or_default(),
        };
        if known.contains_key(&function.hash) {
            return;
        }
        let words = function
            .source
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect();
        known.insert(
            function.hash.clone(),
            Known {
                effects: in_source(&function.source),
                words,
                names: function.names.clone(),
            },
        );
    }

    /// What function `hash` of `resource` may do: its own natives', and those of the resource's
    /// functions it names, and so on.
    fn effects(&self, resource: &str, hash: &str) -> Effects {
        let Some(known) = self.known.get(resource) else {
            return Effects::NONE;
        };
        let mut reached = BTreeSet::from([hash]);
        let mut next = vec![hash];
        let mut effects = Effects::NONE;
        while let Some(function) = next.pop().and_then(|hash| known.get(hash)) {
            effects = effects.and(function.effects);
            for (other, called) in known {
                let named = called
                    .names
                    .iter()
                    .any(|name| function.words.contains(name));
                if named && reached.insert(other) {
                    next.push(other);
                }
            }
        }
        effects
    }

    /// `player`'s game runs function `hash` of `resource` as run `task`: what it may do there.
    pub(crate) fn run(
        &mut self,
        player: u64,
        task: u64,
        (resource, hash): (&str, &str),
    ) -> Effects {
        self.runs.insert((player, task), resource.to_owned());
        self.effects(resource, hash)
    }

    /// Run `task` in `player`'s game is over. Whether it was going.
    pub(crate) fn ended(&mut self, player: u64, task: u64) -> bool {
        self.runs.remove(&(player, task)).is_some()
    }

    /// Whether code of `resource` runs in `player`'s game.
    pub(crate) fn running(&self, player: u64, resource: &str) -> bool {
        self.runs
            .range((player, 0)..=(player, u64::MAX))
            .any(|(_, running)| running == resource)
    }

    /// `resource` stopped: its functions go. The runs that end with it, by player.
    pub(crate) fn forget(&mut self, resource: &str) -> Vec<(u64, u64)> {
        self.known.remove(resource);
        self.end_where(|_, running| running == resource)
    }

    /// `player`'s game is gone, and every run in it: their numbers.
    pub(crate) fn left(&mut self, player: u64) -> Vec<(u64, u64)> {
        self.end_where(|(who, _), _| *who == player)
    }

    fn end_where(&mut self, over: impl Fn(&(u64, u64), &str) -> bool) -> Vec<(u64, u64)> {
        let ended: Vec<(u64, u64)> = self
            .runs
            .iter()
            .filter(|(run, resource)| over(run, resource))
            .map(|(run, _)| *run)
            .collect();
        for run in &ended {
            self.runs.remove(run);
        }
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function(name: &str, body: &str) -> Function {
        let source = format!("function() {body} end");
        Function {
            hash: name.to_owned(),
            source,
            file: "a/server.lua".into(),
            line: 1,
            names: vec![name.to_owned()],
        }
    }

    #[test]
    fn the_two_sides_name_the_effects_with_the_same_bits() {
        for (ours, theirs) in [
            (Effects::MOVES, effect::MOVES),
            (Effects::VELOCITY, effect::VELOCITY),
            (Effects::HEALTH, effect::HEALTH),
            (Effects::ARMOUR, effect::ARMOUR),
            (Effects::INVINCIBLE, effect::INVINCIBLE),
            (Effects::VISIBLE, effect::VISIBLE),
            (Effects::WEAPON, effect::WEAPON),
            (Effects::AMMO, effect::AMMO),
            (Effects::MODEL, effect::MODEL),
            (Effects::COLLISION, effect::COLLISION),
            (Effects::CAMERA, effect::CAMERA),
            (Effects::VEHICLE, effect::VEHICLE),
            (Effects::FROZEN, effect::FROZEN),
            (Effects::ALL, effect::ALL),
        ] {
            assert_eq!(told(ours), theirs);
        }
    }

    #[test]
    fn a_run_may_do_what_its_function_and_those_it_calls_do() {
        let mut functions = Functions::default();
        let push = "Native.Entity.SET_ENTITY_VELOCITY(ped, 0.0, 0.0, 9.0)";
        functions.define("a", &function("Push", push));
        functions.define("a", &function("Fly", "while true do Lift() end"));
        functions.define("a", &function("Lift", "Push() Fly()"));
        functions.define("a", &function("Look", "local pushed = 1"));
        let mut may = |hash| functions.run(1, 1, ("a", hash)).0 & Effects::VELOCITY.0 != 0;
        assert!(may("Push") && may("Lift") && may("Fly"));
        assert!(!may("Look") && !may("unknown"));
        assert!(functions.run(1, 1, ("b", "Push")).is_none());
    }

    #[test]
    fn runs_end_with_their_resource_and_their_game() {
        let mut functions = Functions::default();
        functions.run(1, 10, ("a", "x"));
        functions.run(1, 11, ("b", "x"));
        functions.run(2, 10, ("a", "x"));
        assert!(functions.running(1, "a") && !functions.running(2, "b"));
        assert!(functions.ended(1, 10) && !functions.ended(1, 10));
        assert!(!functions.running(1, "a"));
        assert_eq!(functions.forget("a"), [(2, 10)]);
        assert_eq!(functions.left(1), [(1, 11)]);
        assert!(functions.runs.is_empty());
    }
}
