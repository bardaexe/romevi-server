// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The in-game `ScreenText`'s calls through the Lua runtime's bridge (operation 3): each one's
//! number (the same in `ingame/screentext.lua` of the script runtime), its arguments read and
//! checked again, and its answer.

use romevi_game::ui::screen_text::{Atlas, Texts, layout};
use serde_json::Value;

use super::options;

/// `(name, text, options?)`: keep the text; answers true, or false when this game draws no text.
pub(super) const SET: u64 = 1;
/// `(name)`: take the text away; answers whether it was there.
pub(super) const REMOVE: u64 = 2;
/// `()`: take every text of the resource away; answers whether there was one.
pub(super) const REMOVE_ALL: u64 = 3;
/// `(text, options?)`: how wide the text is, 0 to 1 of the screen; nothing until the fonts are
/// read.
pub(super) const WIDTH: u64 = 4;

/// Call `which` for `resource` with `args`. `possible`: this game can draw text; `fonts`: the
/// fonts, once read.
pub(super) fn call(
    texts: &mut Texts,
    resource: &str,
    which: u64,
    args: &[Value],
    possible: bool,
    fonts: Option<&Atlas>,
) -> Result<Vec<Value>, String> {
    match which {
        SET => {
            let name = string(args, 0, "name")?;
            let text = options::text(string(args, 1, "text")?, args.get(2))?;
            if !possible {
                return Ok(vec![Value::Bool(false)]);
            }
            texts.set(resource, name, text)?;
            Ok(vec![Value::Bool(true)])
        }
        REMOVE => Ok(vec![Value::Bool(
            texts.remove(resource, string(args, 0, "name")?),
        )]),
        REMOVE_ALL => Ok(vec![Value::Bool(texts.remove_all(resource))]),
        WIDTH => {
            let text = options::text(string(args, 0, "text")?, args.get(1))?;
            Ok(fonts
                .and_then(|atlas| atlas.face(text.face))
                .map(|face| vec![Value::from(f64::from(layout::width(face, &text)))])
                .unwrap_or_default())
        }
        _ => Err("this game has no such text call".to_owned()),
    }
}

/// Argument `index` (from 0), a string.
fn string<'a>(args: &'a [Value], index: usize, name: &str) -> Result<&'a str, String> {
    args.get(index)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("argument {} ({name}) must be a string", index + 1))
}
