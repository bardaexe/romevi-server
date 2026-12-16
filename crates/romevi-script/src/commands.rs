// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{ParamKind, Runtime};
use mlua::{Lua, MultiValue, Value};

/// A command's word as its handler gets it: converted to what its param declares (`spec.rs`
/// checked that it fits); a word past the params, or of an undescribed command, as written.
fn value(lua: &Lua, kind: Option<ParamKind>, word: String) -> mlua::Result<Value> {
    let number = |word: &str| -> Value {
        match word.parse::<i64>() {
            Ok(whole) => Value::Integer(whole),
            Err(_) => Value::Number(word.parse::<f64>().unwrap_or(f64::NAN)),
        }
    };
    Ok(match kind {
        Some(ParamKind::Number | ParamKind::Integer | ParamKind::Player) => number(&word),
        Some(ParamKind::Boolean) => Value::Boolean(matches!(
            word.to_ascii_lowercase().as_str(),
            "true" | "on" | "yes" | "1"
        )),
        _ => Value::String(lua.create_string(word)?),
    })
}
impl Runtime { // B-g stub
    pub fn command(&mut self, source: u64, raw: &str, authorized: bool) -> mlua::Result<()> { todo!("B-g §7 command") }
} // B-g stub

/// The usage text, when `error` refused a described command's words: fit to show the person.
pub fn refusal(error: &mlua::Error) -> Option<&str> {
    match error {
        mlua::Error::RuntimeError(text) if text.contains("usage: ") => Some(text),
        _ => None,
    }
}
