// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives a resource may call only within limits: the least value one parameter may take.
//!
//! A player's game simulates part of the shared world for everyone (its own car, the cars and
//! people the server gave it, the street cells it populates). Slowing that game's clock slows
//! all of it for every other player, so on a server nothing may run the world below normal
//! speed: the framework keeps the game's own slow-motion sources at normal speed while a
//! session is up (`romevi_game::clock`), and a resource's call that asks for less is refused
//! here, on the server when the script calls and again in the game before the call is laid out.

use serde_json::Value;

use super::kinds::Native;

/// The game's normal speed for `SET_TIME_SCALE`: 1.0 is real time, less is slow motion.
pub const NORMAL_SPEED: f64 = 1.0;

/// The least value one parameter of a native may take when a resource calls it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    /// The native's name in the table.
    pub native: &'static str,
    /// The parameter's index (0 is the first).
    pub parameter: usize,
    /// The least value it may take.
    pub minimum: f64,
    /// Why, in words for the script's author.
    pub why: &'static str,
}

/// Every limit, one per native.
pub const LIMITS: &[Limit] = &[Limit {
    native: "SET_TIME_SCALE",
    parameter: 0,
    minimum: NORMAL_SPEED,
    why: "on a server the world keeps one clock, and slow motion in one game would slow \
          the cars and people it runs for every other player",
}];

impl Native {
    /// The limit on what a resource may give this native, if it has one.
    pub fn limit(&self) -> Option<&'static Limit> {
        LIMITS.iter().find(|limit| limit.native == self.name)
    }
}

impl Limit {
    /// The limit in a sentence, for the reference.
    pub fn note(&self, native: &Native) -> String {
        let name = native
            .parameters
            .get(self.parameter)
            .map_or("its value", |parameter| parameter.name);
        format!(
            "A resource may not give `{name}` less than {:.1}: {}.",
            self.minimum, self.why
        )
    }
}

/// Whether `args` (in the wire's form, or as a script gave them) keep to `native`'s limit. A
/// value that is not a number is left to the argument checks.
pub(crate) fn check(native: &Native, args: &[Value]) -> Result<(), String> {
    let Some(limit) = native.limit() else {
        return Ok(());
    };
    let Some(given) = args.get(limit.parameter).and_then(Value::as_f64) else {
        return Ok(());
    };
    if given >= limit.minimum {
        return Ok(());
    }
    let parameter = native.parameters.get(limit.parameter);
    Err(format!(
        "{}: argument {} (`{} {}`) is {given}, and it may not be less than {:.1} on a server: {}",
        native.name,
        limit.parameter + 1,
        parameter.map_or("", |p| p.written),
        parameter.map_or("", |p| p.name),
        limit.minimum,
        limit.why
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scratch, marshal, prepare, prepare_exact, table};
    use serde_json::json;

    fn time_scale() -> &'static Native {
        table().callable("Misc", "SET_TIME_SCALE").unwrap()
    }

    #[test]
    fn every_limit_names_a_callable_native_and_one_of_its_parameters() {
        for limit in LIMITS {
            let native = table()
                .all()
                .iter()
                .find(|native| native.name == limit.native)
                .unwrap_or_else(|| panic!("{} is not in the table", limit.native));
            assert!(native.refusal().is_none(), "{}", limit.native);
            assert!(
                limit.parameter < native.parameters.len(),
                "{}",
                limit.native
            );
            assert_eq!(native.limit(), Some(limit));
        }
    }

    #[test]
    fn slow_motion_is_refused_and_normal_speed_or_faster_runs() {
        let native = time_scale();
        for slow in [0.0, 0.1, 0.5, 0.999, -1.0] {
            let error = prepare_exact(native, &[json!(slow)]).unwrap_err();
            assert!(
                error.contains("may not be less than 1.0"),
                "{slow}: {error}"
            );
            assert!(error.contains("`float timeScale`"), "{error}");
            let mut scratch = Scratch::heap(native.scratch_bytes());
            let refused = marshal(native, &[json!(slow)], &mut scratch).err();
            assert!(
                refused.is_some_and(|failure| failure.to_string().contains("may not be less")),
                "{slow}: the game refuses it too"
            );
        }
        for speed in [1.0, 1.5, 2.0] {
            let wire = prepare_exact(native, &[json!(speed)]).unwrap();
            let mut scratch = Scratch::heap(native.scratch_bytes());
            assert!(marshal(native, &wire, &mut scratch).is_ok(), "{speed}");
        }
    }

    #[test]
    fn a_value_left_off_is_zero_and_so_refused_too() {
        assert!(prepare(time_scale(), &[]).is_err());
    }

    #[test]
    fn natives_without_a_limit_are_not_checked() {
        let native = table().callable("Misc", "SET_WIND_SPEED").unwrap();
        assert_eq!(native.limit(), None);
        assert!(prepare_exact(native, &[json!(0.0)]).is_ok());
    }

    #[test]
    fn the_note_names_the_parameter_and_the_least_value() {
        let native = time_scale();
        let note = native.limit().unwrap().note(native);
        assert!(
            note.starts_with("A resource may not give `timeScale` less than 1.0"),
            "{note}"
        );
    }
}
