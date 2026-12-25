// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A text's options as the in-game `ScreenText` hands them over (JSON, checked in the script
//! already), checked again here: what the game draws never takes a value out of its bounds.

use romevi_game::ui::screen_text::{self, Align, Text, layout};
use serde_json::{Map, Value};

/// The options a text takes.
const KNOWN: [&str; 9] = [
    "x", "y", "size", "font", "colour", "align", "wrap", "outline", "shadow",
];
/// A colour's parts: red, green, blue, and alpha when given.
const COLOUR_PARTS: std::ops::RangeInclusive<usize> = 3..=4;

/// `words` with `options` (none, an empty table or an object of [`KNOWN`]), or why not.
pub(super) fn text(words: &str, options: Option<&Value>) -> Result<Text, String> {
    let mut text = Text {
        text: words.to_owned(),
        ..Text::default()
    };
    let empty = Map::new();
    let given = match options {
        None | Some(Value::Null) => &empty,
        Some(Value::Array(list)) if list.is_empty() => &empty,
        Some(Value::Object(given)) => given,
        Some(_) => return Err("the options must be a table".to_owned()),
    };
    if let Some(unknown) = given.keys().find(|key| !KNOWN.contains(&key.as_str())) {
        return Err(format!("there is no option `{unknown}`"));
    }
    text.x = number(given, "x", 0.0, 1.0)?.unwrap_or(text.x);
    text.y = number(given, "y", 0.0, 1.0)?.unwrap_or(text.y);
    text.size = number(given, "size", layout::MIN_SIZE, layout::MAX_SIZE)?.unwrap_or(text.size);
    text.wrap = number(given, "wrap", 0.0, 1.0)?.unwrap_or(text.wrap);
    if let Some(font) = word(given, "font")? {
        text.face =
            screen_text::face_name(font).ok_or_else(|| format!("there is no font `{font}`"))?;
    }
    if let Some(align) = word(given, "align")? {
        text.align = match align {
            "left" => Align::Left,
            "centre" => Align::Centre,
            "right" => Align::Right,
            other => return Err(format!("`align` cannot be `{other}`")),
        };
    }
    if let Some(colour) = colour(given)? {
        text.colour = colour;
    }
    text.outline = switch(given, "outline")?;
    text.shadow = switch(given, "shadow")?;
    Ok(text)
}

/// The option `name` given as a number from `low` to `high`, or none.
fn number(
    given: &Map<String, Value>,
    name: &str,
    low: f32,
    high: f32,
) -> Result<Option<f32>, String> {
    match given.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(|value| value as f32)
            .filter(|value| (low..=high).contains(value))
            .map(Some)
            .ok_or_else(|| format!("`{name}` must be a number from {low} to {high}")),
    }
}

fn word<'a>(given: &'a Map<String, Value>, name: &str) -> Result<Option<&'a str>, String> {
    match given.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(word)) => Ok(Some(word)),
        Some(_) => Err(format!("`{name}` must be a word")),
    }
}

fn switch(given: &Map<String, Value>, name: &str) -> Result<bool, String> {
    match given.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(on)) => Ok(*on),
        Some(_) => Err(format!("`{name}` must be true or false")),
    }
}

/// `colour`: three or four whole numbers from 0 to 255 (alpha 255 when left out); none when not
/// given.
fn colour(given: &Map<String, Value>) -> Result<Option<[u8; 4]>, String> {
    let refused = || "`colour` must be { r, g, b } or { r, g, b, a }, each 0 to 255".to_owned();
    let parts = match given.get("colour") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(parts)) => parts,
        Some(_) => return Err(refused()),
    };
    // A list whose alpha the script left out arrives with a null in its place.
    let parts: Vec<&Value> = parts.iter().filter(|part| !part.is_null()).collect();
    if !COLOUR_PARTS.contains(&parts.len()) {
        return Err(refused());
    }
    let mut colour = [u8::MAX; 4];
    for (slot, part) in colour.iter_mut().zip(parts) {
        *slot = part
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(refused)?;
    }
    Ok(Some(colour))
}
