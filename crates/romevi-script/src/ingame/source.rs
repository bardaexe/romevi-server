// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Taking an in-game function's text out of the server script it is written in, and checking
//! that the text is the function: compiled on its own, on the same lines, it must make the
//! same code. A game is only ever sent source text, never bytecode.

use super::dump::{self, Globals};
use crate::lex::{Kind, tokens};
use std::collections::BTreeMap;

/// The longest script an in-game function is looked for in.
const MAX_SCRIPT: usize = 4 * 1024 * 1024;
/// The highest line an in-game function may start on.
const MAX_LINE: usize = 200_000;

/// An in-game function as written.
#[derive(Debug)]
pub(crate) struct Written {
    /// `function(...) ... end`.
    pub source: String,
    /// `resource/path`.
    pub file: String,
    pub line: u32,
    /// The globals it reads (with the line of the first read) and writes.
    pub globals: Globals,
}

/// What a game compiles: the text on its line, so that errors name the server script's lines.
pub fn chunk(source: &str, line: u32) -> String {
    let mut text = "\n".repeat((line as usize).saturating_sub(1));
    text.push_str("return ");
    text.push_str(source);
    text
}

/// Find `function` among `scripts` (a resource's scripts by path, as they were compiled).
pub(crate) fn extract(
    lua: &mlua::Lua,
    function: &mlua::Function,
    resource: &str,
    scripts: &BTreeMap<String, String>,
) -> Result<Written, String> {
    let info = function.info();
    if info.what != "Lua" {
        return Err(
            "only a Lua function written in the resource's scripts can run in a game".into(),
        );
    }
    let chunk_name = info.source.unwrap_or_default();
    let path = chunk_name
        .strip_prefix('@')
        .ok_or("only a function written in the resource's scripts can run in a game")?;
    let path = path
        .strip_prefix(resource)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path);
    let text = scripts
        .get(path)
        .ok_or_else(|| format!("{path} is not one of the resource's scripts"))?;
    let file = format!("{resource}/{path}");
    let (first, last) = (
        info.line_defined.unwrap_or(0),
        info.last_line_defined.unwrap_or(0),
    );
    let place = format!("{file}:{first}");
    if text.len() > MAX_SCRIPT || first == 0 || first > MAX_LINE {
        return Err(format!(
            "{place}: the script is too long to take functions from"
        ));
    }
    let original = dump::parse(&function.dump(false))?;
    if let Some(name) = original.captured().first() {
        return Err(format!(
            "{place}: the in-game function uses `{name}`, a local variable of the server script. \
             It runs in the player's game, where the server's variables are not: pass the value \
             as an argument (fn:Run(player, {name})), or make it a global if it is another \
             in-game function"
        ));
    }
    for (start, end) in candidates(text, first, last) {
        let mut source = String::from("function");
        source.push_str(&text[start..end]);
        if source.len() > romevi_session::packet::MAX_FUNCTION {
            return Err(format!(
                "{place}: an in-game function is at most {} KiB of text",
                romevi_session::packet::MAX_FUNCTION / crate::KIB
            ));
        }
        if compiles_to(lua, (&source, &chunk_name, first), &original)? {
            return Ok(Written {
                source,
                file,
                line: first as u32,
                globals: original.globals(),
            });
        }
    }
    Err(format!(
        "{place}: the function's text was not found; write it in the script as \
         InGameFunction(function(...) ... end)"
    ))
}

/// Whether `source`, compiled as a chunk of `chunk_name` at line `first`, holds a function with
/// the same code as `original`; text that does not compile does not.
fn compiles_to(
    lua: &mlua::Lua,
    (source, chunk_name, first): (&str, &str, usize),
    original: &dump::Proto,
) -> Result<bool, String> {
    let Ok(compiled) = lua
        .load(chunk(source, first as u32))
        .set_mode(mlua::ChunkMode::Text)
        .set_name(chunk_name)
        .into_function()
    else {
        return Ok(false);
    };
    let Some(alone) = dump::parse(&compiled.dump(false))?
        .protos
        .into_iter()
        .next()
    else {
        return Ok(false);
    };
    Ok(alone.same_code(original))
}

/// Where the functions that start on line `first` and end on line `last` are: from just after
/// their `function` word (and the name a declaration gives) to past their `end`.
fn candidates(text: &str, first: usize, last: usize) -> Vec<(usize, usize)> {
    let words = tokens(text);
    let mut lines = Vec::with_capacity(words.len());
    let (mut line, mut counted) = (1, 0);
    for word in &words {
        line += text.as_bytes()[counted..word.start]
            .iter()
            .filter(|b| **b == b'\n')
            .count();
        counted = word.start;
        lines.push(line);
    }
    let is = |index: usize, word: &str| {
        words
            .get(index)
            .is_some_and(|token| &text[token.start..token.end] == word)
    };
    let mut found = Vec::new();
    for (index, token) in words.iter().enumerate() {
        if lines[index] != first || token.kind != Kind::Name || !is(index, "function") {
            continue;
        }
        // `function name.field(...)`: the parameters start at the parenthesis.
        let Some(open) = (index + 1..words.len()).find(|at| is(*at, "(")) else {
            continue;
        };
        if (index + 1..open).any(|at| words[at].kind != Kind::Name && !is(at, ".")) {
            continue;
        }
        let mut depth = 1usize;
        for at in open..words.len() {
            if words[at].kind != Kind::Name {
                continue;
            }
            match &text[words[at].start..words[at].end] {
                "function" | "do" | "if" | "repeat" => depth += 1,
                "end" | "until" => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                if lines[at] == last && is(at, "end") {
                    found.push((words[open].start, words[at].end));
                }
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripts(text: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("server.lua".to_owned(), text.to_owned())])
    }

    fn take(text: &str, global: &str) -> Result<Written, String> {
        let lua = mlua::Lua::new();
        lua.load(text).set_name("@hud/server.lua").exec().unwrap();
        let function: mlua::Function = lua.globals().get(global).unwrap();
        extract(&lua, &function, "hud", &scripts(text))
    }

    #[test]
    fn the_text_is_found_wherever_the_function_is_written() {
        let text = r#"
-- A comment with function ... end in it.
local shown = 1
First = function(a) return a, "end" end Second = function(b, ...) if b then return ... end end
function Declared(x)
    local t = { f = function() end }
    for i = 1, 3 do x = x + i end
    repeat x = x - 1 until x < 0
    while false do end
    return [[ end ]], x
end
Nested = (function() return function(c) return c + 1 end end)()
"#;
        let first = take(text, "First").unwrap();
        assert_eq!(first.source, r#"function(a) return a, "end" end"#);
        assert_eq!((first.file.as_str(), first.line), ("hud/server.lua", 4));
        let second = take(text, "Second").unwrap();
        assert_eq!(
            second.source,
            "function(b, ...) if b then return ... end end"
        );
        let declared = take(text, "Declared").unwrap();
        assert!(declared.source.starts_with("function(x)\n    local t"));
        assert!(declared.source.ends_with("return [[ end ]], x\nend"));
        assert_eq!(declared.line, 5);
        assert_eq!(
            take(text, "Nested").unwrap().source,
            "function(c) return c + 1 end"
        );
        // Compiled where the game compiles it, errors name the server script's line.
        let lua = mlua::Lua::new();
        let error = lua
            .load(chunk("function()\n  error('here')\nend", 7))
            .set_name("@hud/server.lua")
            .eval::<mlua::Function>()
            .unwrap()
            .call::<()>(())
            .unwrap_err();
        assert!(
            error.to_string().contains("hud/server.lua:8: here"),
            "{error}"
        );
    }

    #[test]
    fn a_captured_local_is_named_and_globals_are_listed() {
        let text = "local count = 3\nUses = function() return count end\n\
                    Reads = function() Shown = Native.Entity.GET_ENTITY_COORDS(Native.Player.PLAYER_PED_ID()) return Helper() end\n";
        let error = take(text, "Uses").unwrap_err();
        assert!(error.starts_with("hud/server.lua:2: "), "{error}");
        assert!(error.contains("`count`"), "{error}");
        let reads = take(text, "Reads").unwrap();
        assert_eq!(
            reads.globals.reads.keys().collect::<Vec<_>>(),
            ["Helper", "Native"]
        );
        assert_eq!(reads.globals.writes.iter().collect::<Vec<_>>(), ["Shown"]);
    }

    #[test]
    fn what_is_not_written_in_a_script_is_refused() {
        let lua = mlua::Lua::new();
        let print: mlua::Function = lua.globals().get("print").unwrap();
        assert!(extract(&lua, &print, "hud", &scripts("")).is_err());
        let made: mlua::Function = lua
            .load("return function() end")
            .set_name("=made")
            .eval()
            .unwrap();
        assert!(extract(&lua, &made, "hud", &scripts("")).is_err());
        // The script changed under it (or the chunk is not the resource's): not found.
        let elsewhere: mlua::Function = lua
            .load("return function() return 1 end")
            .set_name("@hud/server.lua")
            .eval()
            .unwrap();
        let error = extract(
            &lua,
            &elsewhere,
            "hud",
            &scripts("return function() return 2 end"),
        )
        .unwrap_err();
        assert!(error.contains("not found"), "{error}");
    }
}
