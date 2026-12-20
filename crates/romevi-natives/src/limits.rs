// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives a resource may call only within limits: the least or the most value one parameter
//! may take.
//!
//! A player's game simulates part of the shared world for everyone (its own car, the cars and
//! people the server gave it, the street cells it populates). Slowing that game's clock slows
//! all of it for every other player, so on a server nothing may run the world below normal
//! speed: the framework keeps the game's own slow-motion sources at normal speed while a
//! session is up (`romevi_game::clock`), and a resource's call that asks for less is refused
//! here, on the server when the script calls and again in the game before the call is laid out.
//!
//! A native that writes as many bytes as an argument says into a buffer it is given has that
//! argument held to the buffer's size ([`OUT_BYTES`]).

use super::layout::OUT_BYTES;

use serde_json::Value;

use super::kinds::Native;

/// The game's normal speed for `SET_TIME_SCALE`: 1.0 is real time, less is slow motion.
pub const NORMAL_SPEED: f64 = 1.0;

/// The least and the most value one parameter of a native may take when a resource calls it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    /// The native's name in the table.
    pub native: &'static str,
    /// The parameter's index (0 is the first).
    pub parameter: usize,
    /// The least value it may take.
    pub minimum: Option<f64>,
    /// The most value it may take.
    pub maximum: Option<f64>,
    /// Why, in words for the script's author.
    pub why: &'static str,
}

/// The least size of a text label buffer: room for the NUL.
const LEAST_BUFFER: f64 = 1.0;

/// Every limit, one per native.
pub const LIMITS: &[Limit] = &[
    Limit {
        native: "SET_TIME_SCALE",
        parameter: 0,
        minimum: Some(NORMAL_SPEED),
        maximum: None,
        why: "on a server the world keeps one clock, and slow motion in one game would slow \
              the cars and people it runs for every other player",
    },
    // `+0x3E94F90` copies `min(length, bufferSize - 1)` bytes and a NUL: 0 would copy all.
    Limit {
        native: "_STRING_TO_TEXT_LABEL",
        parameter: 2,
        minimum: Some(LEAST_BUFFER),
        maximum: Some(OUT_BYTES as f64),
        why: "the game writes that many bytes into the buffer it is given",
    },
];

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
            "A resource may not give `{name}` {}: {}.",
            self.bounds(native),
            self.why
        )
    }

    /// "less than 1.0", "more than 512", or both: whole numbers for a whole-number parameter.
    fn bounds(&self, native: &Native) -> String {
        let whole = native
            .parameters
            .get(self.parameter)
            .is_some_and(|parameter| parameter.kind == super::kinds::Kind::Int32);
        let number = |value: f64| {
            if whole {
                format!("{value:.0}")
            } else {
                format!("{value:.1}")
            }
        };
        let less = self
            .minimum
            .map(|least| format!("less than {}", number(least)));
        let more = self
            .maximum
            .map(|most| format!("more than {}", number(most)));
        [less, more]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" or ")
    }

    fn keeps(&self, given: f64) -> bool {
        self.minimum.is_none_or(|least| given >= least)
            && self.maximum.is_none_or(|most| given <= most)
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
    if limit.keeps(given) {
        return Ok(());
    }
    let parameter = native.parameters.get(limit.parameter);
    Err(format!(
        "{}: argument {} (`{} {}`) is {given}, and it may not be {} on a server: {}",
        native.name,
        limit.parameter + 1,
        parameter.map_or("", |p| p.written),
        parameter.map_or("", |p| p.name),
        limit.bounds(native),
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

    fn text_label() -> &'static Native {
        table().callable("Misc", "_STRING_TO_TEXT_LABEL").unwrap()
    }

    #[test]
    fn a_text_label_s_size_is_held_to_its_buffer() {
        let native = text_label();
        let given = |size: Value| vec![json!("label"), json!({"out": 1}), size];
        for (size, refused) in [
            (json!(0), true),
            (json!(-1), true),
            (json!(513), true),
            (json!(1), false),
            (json!(512), false),
        ] {
            let prepared = prepare_exact(native, &given(size.clone()));
            assert_eq!(prepared.is_err(), refused, "{size}: {prepared:?}");
            if let Err(error) = prepared {
                assert!(
                    error.contains("may not be less than 1 or more than 512"),
                    "{error}"
                );
            }
            // The game refuses what a forged wire gives, too.
            let mut scratch = Scratch::heap(native.scratch_bytes());
            let marshalled = marshal(native, &given(size.clone()), &mut scratch).map(|_| ());
            assert_eq!(marshalled.is_err(), refused, "{size}");
        }
    }

    #[test]
    fn every_size_argument_next_to_a_written_pointer_is_limited_or_known() {
        // Natives whose `size` argument is not how far the game writes, read from their handlers.
        const KNOWN: &[&str] = &[];
        for native in table()
            .all()
            .iter()
            .filter(|native| native.refusal().is_none())
        {
            let sized = native.parameters.iter().position(|parameter| {
                matches!(parameter.name, "bufferSize" | "size")
                    && parameter.kind == crate::Kind::Int32
            });
            let pointer = native
                .parameters
                .iter()
                .any(|parameter| matches!(parameter.kind, crate::Kind::Pointer(_)));
            if let (Some(at), true) = (sized, pointer) {
                assert!(
                    native.limit().is_some_and(|limit| limit.parameter == at)
                        || KNOWN.contains(&native.name),
                    "{}: a size argument with no limit",
                    native.name
                );
            }
        }
    }

    #[test]
    fn the_note_names_the_parameter_and_the_least_value() {
        let native = time_scale();
        let note = native.limit().unwrap().note(native);
        assert!(
            note.starts_with("A resource may not give `timeScale` less than 1.0:"),
            "{note}"
        );
        let label = text_label();
        let note = label.limit().unwrap().note(label);
        assert!(
            note.starts_with("A resource may not give `bufferSize` less than 1 or more than 512:"),
            "{note}"
        );
    }
}
