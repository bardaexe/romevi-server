// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A TOML value as the text the server keeps for a setting, by what the setting takes; and the
//! other way round, a setting's text as server.toml writes it. One spelling for each value: a
//! switch is `true` or `false`, a number is a number, a word is in quotes.
use super::registry::{Place, Setting, Takes, listed};
use std::fmt::Write;
use toml::{
    Spanned,
    de::{DeInteger, DeValue},
};

/// The text of `value` for `setting`; or what the setting takes instead.
pub(super) fn text(setting: &Setting, value: &DeValue<'_>) -> Result<String, String> {
    let place = setting.place;
    let text = match (setting.takes, value) {
        (Takes::Switch, DeValue::Boolean(on)) => Some(if *on { "on" } else { "off" }.to_owned()),
        (Takes::Whole(..), DeValue::Integer(number)) => {
            // Out of range below nothing or above everything: the setting says its range.
            Some(whole(number).map_or_else(|| "out of range".to_owned(), |n| n.to_string()))
        }
        (Takes::Number(..), DeValue::Integer(_) | DeValue::Float(_)) => {
            Some(number(value).map_or_else(|| "out of range".to_owned(), |n| n.to_string()))
        }
        (Takes::Choice(words), DeValue::String(word)) => {
            // Exactly the word, as the file's one spelling of it.
            if !words.contains(&word.as_ref()) {
                return Err(format!("{place} must be {}", quoted(words)));
            }
            Some(word.to_string())
        }
        (Takes::Text, DeValue::String(text)) => Some(text.to_string()),
        (Takes::List { .. }, DeValue::Array(items)) => words(items),
        (Takes::Points { .. }, DeValue::Array(items)) => points(items),
        _ => None,
    };
    let text = text.ok_or_else(|| {
        let wanted = wanted(setting);
        match value {
            // It is a list; what is in it is wrong.
            DeValue::Array(_)
                if matches!(setting.takes, Takes::List { .. } | Takes::Points { .. }) =>
            {
                format!("{place} takes {wanted}")
            }
            _ => format!("{place} takes {wanted}, not {}", kind(value)),
        }
    })?;
    // A list's own message says how many words, not that one of them has white space.
    setting.check(&text).map_err(|error| error.to_string())?;
    Ok(text)
}

/// What `setting` takes, as a message says it.
fn wanted(setting: &Setting) -> String {
    let key = setting.place.key;
    match setting.takes {
        Takes::Switch => "true or false".to_owned(),
        Takes::Whole(low, ..) => {
            let example = setting.default.shown().unwrap_or_else(|| low.to_string());
            format!("a whole number ({key} = {example})")
        }
        Takes::Number(low, ..) => {
            let example = setting.default.shown().unwrap_or_else(|| low.to_string());
            format!("a number ({key} = {example})")
        }
        Takes::Choice(words) => format!("{}, in quotes", quoted(words)),
        Takes::Text => "text in quotes".to_owned(),
        Takes::List { .. } => {
            "a list of words without spaces, each in quotes ([\"one\", \"two\"])".to_owned()
        }
        Takes::Points { .. } => {
            "a list of places, each [x, y, z] or [x, y, z, heading] in numbers".to_owned()
        }
    }
}

/// `words` in quotes: `"off", "log" or "refuse"`.
fn quoted(words: &[&str]) -> String {
    let quoted: Vec<String> = words.iter().map(|word| format!("\"{word}\"")).collect();
    listed(&quoted.iter().map(String::as_str).collect::<Vec<_>>(), "or")
}

/// What a value is, as a message says it.
pub(super) fn kind(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "text",
        DeValue::Integer(_) => "a whole number",
        DeValue::Float(_) => "a number with decimals",
        DeValue::Boolean(_) => "true or false",
        DeValue::Datetime(_) => "a date",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    }
}

/// The number an integer is, whatever its base.
pub(super) fn whole(number: &DeInteger<'_>) -> Option<i64> {
    i64::from_str_radix(number.as_str(), number.radix()).ok()
}

/// The number a value is, when it is one and finite.
pub(super) fn number(value: &DeValue<'_>) -> Option<f64> {
    match value {
        DeValue::Integer(integer) => whole(integer).map(|integer| integer as f64),
        DeValue::Float(float) => float.as_str().parse().ok().filter(|n: &f64| n.is_finite()),
        _ => None,
    }
}

/// `count` numbers of a list, or none when it is anything else.
pub(super) fn numbers<const COUNT: usize>(value: &DeValue<'_>) -> Option<[f32; COUNT]> {
    let items = value.as_array()?;
    let numbers: Option<Vec<f32>> = items
        .iter()
        .map(|item| number(item.get_ref()).map(|number| number as f32))
        .collect();
    numbers?.try_into().ok()
}

/// A list of words, one space between two; none when one is not a word.
fn words(items: &[Spanned<DeValue<'_>>]) -> Option<String> {
    let words: Option<Vec<&str>> = items
        .iter()
        .map(|item| {
            let word = item.get_ref().as_str()?;
            let plain = !word.is_empty() && !word.contains(char::is_whitespace);
            plain.then_some(word)
        })
        .collect();
    Some(words?.join(" "))
}

/// A list of places, a comma between two; none when one is not a place.
fn points(items: &[Spanned<DeValue<'_>>]) -> Option<String> {
    let mut text = String::new();
    for item in items {
        let mut separator = if text.is_empty() { "" } else { ", " };
        for value in item.get_ref().as_array()?.iter() {
            write!(text, "{separator}{}", number(value.get_ref())?).ok()?;
            separator = " ";
        }
    }
    Some(text)
}

/// The value `text` of a setting that takes `takes`, as server.toml writes it. `text` is one
/// the setting takes.
pub fn written(takes: Takes, text: &str) -> String {
    let text = text.trim();
    let list = |items: Vec<String>| format!("[{}]", items.join(", "));
    match takes {
        Takes::Switch => super::switch(text).unwrap_or(false).to_string(),
        Takes::Number(..) | Takes::Whole(..) => text.to_owned(),
        Takes::Choice(words) => string(super::choice(words, text).unwrap_or(text)),
        Takes::Text => string(text),
        Takes::List { .. } => list(text.split_whitespace().map(string).collect()),
        Takes::Points { .. } => {
            let entries = text.split(',').filter(|entry| !entry.trim().is_empty());
            let numbers = |entry: &str| entry.split_whitespace().map(str::to_owned).collect();
            list(entries.map(|entry| list(numbers(entry))).collect())
        }
    }
}

/// `text` as a TOML string.
pub fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => out.extend(['\\', character]),
            control if control.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(control));
            }
            plain => out.push(plain),
        }
    }
    out.push('"');
    out
}

/// The lines of server.toml that give `place` the TOML value `value`: its table and its key.
pub fn lines(place: Place, value: &str) -> String {
    if place.table.is_empty() {
        format!("{} = {value}", place.key)
    } else {
        format!("[{}]\n{} = {value}", place.table, place.key)
    }
}
