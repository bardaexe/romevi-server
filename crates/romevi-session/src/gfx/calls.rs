// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What an in-game function asks of a game movie (the in-game `Gfx`), as the Lua runtime hands it
//! to the framework: which call, and its arguments as JSON. Never on the wire.
//!
//! | Call | Arguments | Answer |
//! |---|---|---|
//! | [`CREATE`] | movie number, file, x, y, width, height, order | none; `false` when the resource's files have not come to this game yet: nothing was made, ask again |
//! | [`PLACE`] | movie number, x, y, width, height, order | none |
//! | [`SHOW`] | movie number, shown | none |
//! | [`SET`] | movie number, path, value | none |
//! | [`GET`] | movie number, path | the value, or nothing |
//! | [`CALL`] | movie number, path, arguments... | what it returned, or nothing |
//! | [`DELETE`] | movie number | none |

use super::limits;
use serde_json::Value;

pub const CREATE: u64 = 1;
pub const PLACE: u64 = 2;
pub const SHOW: u64 = 3;
pub const SET: u64 = 4;
pub const GET: u64 = 5;
pub const CALL: u64 = 6;
pub const DELETE: u64 = 7;

/// The longest path under a movie's root.
pub const MAX_PATH: usize = 256;
/// The most arguments a call passes (the game's player keeps up to ten on its stack).
pub const MAX_ARGUMENTS: usize = 10;
/// The orders a movie may take among the resources' movies.
pub const MOST_ORDER: i64 = 1000;

/// Where a movie is on the screen: its corner and size as parts of the screen (0 to 1), and its
/// order among the resources' movies (higher draws later).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub rect: [f64; 4],
    pub order: i64,
}

impl Place {
    /// Why it cannot be used, if it cannot.
    pub fn problem(&self) -> Option<String> {
        let [x, y, width, height] = self.rect;
        if !self.rect.iter().all(|part| part.is_finite())
            || !(0.0..=1.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
            || width <= 0.0
            || height <= 0.0
            || width > 1.0
            || height > 1.0
        {
            return Some(
                "x and y are from 0 to 1, width and height above 0 and at most 1 (parts of the \
                 screen)"
                    .to_owned(),
            );
        }
        if !(0..=MOST_ORDER).contains(&self.order) {
            return Some(format!("order is from 0 to {MOST_ORDER}"));
        }
        None
    }
}

/// Why `path` cannot name something under a movie's root: names of letters, digits and `_`,
/// joined by dots (`title.text`, `bar.gotoAndStop`).
pub fn path_problem(path: &str) -> Option<String> {
    let names_ok = path.split('.').all(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
    });
    if path.is_empty() || path.len() > MAX_PATH || !names_ok {
        return Some(format!(
            "`{path}` is not a path: names of letters, digits and `_` joined by dots, at most \
             {MAX_PATH} characters (title.text)"
        ));
    }
    None
}

/// Why `value` cannot go to a movie: only nil, booleans, numbers and text up to
/// [`limits::MAX_TEXT`] bytes do.
pub fn value_problem(value: &Value) -> Option<String> {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => None,
        Value::String(text) if text.len() <= limits::MAX_TEXT => None,
        Value::String(_) => Some(format!(
            "a text for a movie is at most {} bytes",
            limits::MAX_TEXT
        )),
        _ => Some("a movie takes nil, booleans, numbers and text, not tables".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_on_the_screen() {
        let place = |rect, order| Place { rect, order }.problem();
        assert!(place([0.8, 0.85, 0.18, 0.12], 0).is_none());
        assert!(place([0.0, 0.0, 1.0, 1.0], MOST_ORDER).is_none());
        assert!(place([1.2, 0.0, 0.1, 0.1], 0).is_some());
        assert!(place([0.0, 0.0, 0.0, 0.1], 0).is_some());
        assert!(place([0.0, f64::NAN, 0.1, 0.1], 0).is_some());
        assert!(place([0.0, 0.0, 0.1, 0.1], -1).unwrap().contains("order"));
    }

    #[test]
    fn paths_are_dotted_names() {
        assert!(path_problem("title.text").is_none());
        assert!(path_problem("bar.gotoAndStop").is_none());
        assert!(path_problem("_root").is_none());
        for bad in ["", "a..b", ".a", "a.", "a b", "a/b", "a[0]"] {
            assert!(path_problem(bad).is_some(), "{bad}");
        }
        assert!(path_problem(&"a".repeat(MAX_PATH + 1)).is_some());
    }

    #[test]
    fn values_are_plain_and_short() {
        assert!(value_problem(&Value::Null).is_none());
        assert!(value_problem(&serde_json::json!(88.5)).is_none());
        assert!(value_problem(&serde_json::json!("a".repeat(limits::MAX_TEXT))).is_none());
        assert!(value_problem(&serde_json::json!("a".repeat(limits::MAX_TEXT + 1))).is_some());
        assert!(value_problem(&serde_json::json!({ "a": 1 })).is_some());
        assert!(value_problem(&serde_json::json!([1])).is_some());
    }
}
