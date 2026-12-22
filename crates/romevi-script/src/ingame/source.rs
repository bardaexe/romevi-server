// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Taking an in-game function's text out of the server script it is written in, and checking
//! that the text is the function: compiled on its own, on the same lines, it must make the
//! same code. A game is only ever sent source text, never bytecode.

use super::dump::{self, Globals};
use crate::{
    lex::{Kind, Token, tokens},
    sandbox::Warnings,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The longest script an in-game function is looked for in.
const MAX_SCRIPT: usize = 4 * 1024 * 1024;
/// The highest line an in-game function may start on.
const MAX_LINE: usize = 200_000;

/// An in-game function as written.
#[derive(Debug)]
pub(crate) struct Written {
    /// `function(...) ... end`, or a lambda (`|...| -> ...`).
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
/// `lua` is the resource's state: a text is compiled in its language mode, as a game does.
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
    let warnings = Warnings::of(lua);
    let attempt = Attempt {
        lua,
        warnings: &warnings,
        chunk_name: &chunk_name,
        line: first,
        original: &original,
    };
    if let Some(source) = attempt.find(text, last, &place)? {
        return Ok(Written {
            source,
            file,
            line: first as u32,
            globals: original.globals(),
        });
    }
    Err(format!(
        "{place}: the function's text was not found; write it in the script as \
         InGameFunction(function(...) ... end){}",
        own_names_hint(&warnings, &file, text)
    ))
}

/// What to add when the script changed what Pluto's keywords mean in it: a game compiles the
/// function alone and knows nothing of that.
fn own_names_hint(warnings: &Warnings, file: &str, text: &str) -> String {
    let uses = tokens(text)
        .iter()
        .any(|token| &text[token.start..token.end] == "pluto_use");
    let names = warnings.keywords_as_names(file);
    if !uses && names.is_empty() {
        return String::new();
    }
    let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    let and_names = if quoted.is_empty() {
        String::new()
    } else {
        format!(" and its names {}", quoted.join(", "))
    };
    format!(
        ". An in-game function is compiled on its own in the player's game, where this script's \
         pluto_use{and_names} are not known: use compatible_mode in the manifest, the pluto_ \
         names, or rename"
    )
}

/// What a text compiled on its own is.
enum Compiled {
    /// The function looked for.
    Same,
    /// Another function.
    Other,
    /// Not a whole expression.
    Broken,
}

/// The function looked for, and how a text of it is compiled.
struct Attempt<'a> {
    lua: &'a mlua::Lua,
    warnings: &'a Arc<Warnings>,
    chunk_name: &'a str,
    line: usize,
    original: &'a dump::Proto,
}

impl Attempt<'_> {
    /// The part of `text` that starts on the function's line and compiles to it. The words only
    /// propose where it may start and end; the compiler decides, so neither the language mode
    /// nor the blocks Pluto has need knowing here. The warnings of what is tried are dropped.
    fn find(&self, text: &str, last: usize, place: &str) -> Result<Option<String>, String> {
        self.warnings.set_quiet(true);
        let found = self.search(text, last, place);
        self.warnings.set_quiet(false);
        found
    }

    fn search(&self, text: &str, last: usize, place: &str) -> Result<Option<String>, String> {
        let words = Words::of(text);
        let mut too_long = false;
        for start in words.starts(self.line) {
            for end in words.ends(&start, last) {
                let source = format!("{}{}", start.word, &text[start.from..end]);
                if source.len() > romevi_session::packet::MAX_FUNCTION {
                    too_long = true;
                    break;
                }
                match self.compile(&source, start.lambda)? {
                    Compiled::Same => return Ok(Some(source)),
                    // The function that starts here ends here, and it is another one.
                    Compiled::Other if !start.lambda => break,
                    Compiled::Other | Compiled::Broken => {}
                }
            }
        }
        if too_long {
            return Err(format!(
                "{place}: an in-game function is at most {} KiB of text",
                romevi_session::packet::MAX_FUNCTION / crate::KIB
            ));
        }
        Ok(None)
    }

    /// `source` compiled as a chunk on the function's line, compared with the function.
    fn compile(&self, source: &str, lambda: bool) -> Result<Compiled, String> {
        let compiled = self
            .lua
            .load(chunk(source, self.line as u32))
            .set_mode(mlua::ChunkMode::Text)
            .set_name(self.chunk_name)
            .into_function();
        let Ok(compiled) = compiled else {
            return Ok(Compiled::Broken);
        };
        let chunk = dump::parse(&compiled.dump(false))?;
        // The last one: Pluto puts the functions of its own operators before it.
        let same = chunk.protos.last().is_some_and(|alone| {
            if lambda {
                alone.same_lambda(self.original)
            } else {
                alone.same_code(self.original)
            }
        });
        Ok(if same {
            Compiled::Same
        } else {
            Compiled::Other
        })
    }
}

/// Where a function may start.
struct Start {
    /// What its text begins with: `function`, whose name in a declaration is left out, or
    /// nothing before a lambda.
    word: &'static str,
    /// Where the rest of its text starts.
    from: usize,
    /// The last word of its head: the parenthesis of its parameters, or a lambda's arrow.
    head: usize,
    lambda: bool,
}

/// A script's words, each with its line.
struct Words<'a> {
    text: &'a str,
    words: Vec<Token>,
    lines: Vec<usize>,
}

impl<'a> Words<'a> {
    fn of(text: &'a str) -> Self {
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
        Self { text, words, lines }
    }

    fn is(&self, index: usize, word: &str) -> bool {
        self.words
            .get(index)
            .is_some_and(|token| &self.text[token.start..token.end] == word)
    }

    /// The functions and lambdas that may start on `line`.
    fn starts(&self, line: usize) -> Vec<Start> {
        (0..self.words.len())
            .filter(|index| self.lines[*index] == line)
            .filter_map(|index| self.function_at(index).or_else(|| self.lambda_at(index)))
            .collect()
    }

    /// `function(...)`, or `function name.field(...)`: the text goes on at the parenthesis.
    fn function_at(&self, index: usize) -> Option<Start> {
        if !self.is(index, "function") {
            return None;
        }
        let open = (index + 1..self.words.len()).find(|at| self.is(*at, "("))?;
        let named =
            (index + 1..open).all(|at| self.words[at].kind == Kind::Name || self.is(at, "."));
        named.then(|| Start {
            word: "function",
            from: self.words[open].start,
            head: open,
            lambda: false,
        })
    }

    /// `|a, b| -> ...`: a second `|`, then an arrow, with at most the types the lambda gives
    /// back and its attributes between them.
    fn lambda_at(&self, index: usize) -> Option<Start> {
        if !self.is(index, "|") {
            return None;
        }
        let close = (index + 1..self.words.len()).find(|at| self.is(*at, "|"))?;
        let arrow = (close + 1..self.words.len()).find(|at| {
            self.words[*at].kind != Kind::Name
                && ![":", "?", "|", "<", ">", ","]
                    .iter()
                    .any(|word| self.is(*at, word))
        })?;
        self.is(arrow, "->").then(|| Start {
            word: "",
            from: self.words[index].start,
            head: arrow,
            lambda: true,
        })
    }

    /// Where the function from `start` may end, nearest first: past each `end` on its last line,
    /// or, for a lambda whose body is an expression, past any word up to that line.
    fn ends(&self, start: &Start, last: usize) -> Vec<usize> {
        let body = start.head + 1;
        let expression = start.lambda && !self.is(body, "do");
        (body..self.words.len())
            .take_while(|at| self.lines[*at] <= last)
            // The line a lambda ends on is that of the word after it (`Proto::same_lambda`).
            .filter(|at| {
                expression || (self.is(*at, "end") && (start.lambda || self.lines[*at] == last))
            })
            .map(|at| self.words[at].end)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;

    fn scripts(text: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("server.lua".to_owned(), text.to_owned())])
    }

    fn take(text: &str, global: &str) -> Result<Written, String> {
        let lua = Sandbox::scratch(false).unwrap().lua;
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
        let lua = Sandbox::scratch(false).unwrap().lua;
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
        let lua = Sandbox::scratch(false).unwrap().lua;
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
    #[test]
    fn pluto_s_own_syntax_is_found_too() {
        let text = r#"
Short = |a, b| -> a + b
Wrapped = (function(f) return f end)(|p| -> p != nil and $"{p} end" or "none")
Long = |a| -> do
    if a do return 1 end
    return 2
end
Mixed = function(kind)
    kind //= 2
    switch kind do
        case 1: return "one"
        default: return [[end]]
    end
end
Holds = function()
    local class Car
        function Name() return "car" end
    end
    return new Car()
end
"#;
        let source = |name: &str| take(text, name).unwrap().source;
        assert_eq!(source("Short"), "|a, b| -> a + b");
        assert_eq!(
            source("Wrapped"),
            r#"|p| -> p != nil and $"{p} end" or "none""#
        );
        assert!(source("Long").ends_with("return 2\nend"));
        assert!(source("Mixed").ends_with("[[end]]\n    end\nend"));
        assert!(source("Holds").ends_with("return new Car()\nend"));
    }

    #[test]
    fn a_script_that_uses_a_keyword_as_a_name_is_told_the_game_does_not_know() {
        let text = "local function new(x) return x end\nlocal unused = new\n\
                    Uses = function() local a = 1 return new end\n";
        let lua = Sandbox::scratch(false).unwrap().lua;
        lua.load(text).set_name("@hud/server.lua").exec().unwrap();
        let hint = own_names_hint(&Warnings::of(&lua), "hud/server.lua", text);
        assert!(hint.contains("'new'"), "{hint}");
        assert!(hint.contains("compatible_mode"), "{hint}");
        assert_eq!(
            own_names_hint(&Warnings::of(&lua), "hud/other.lua", "print(1)"),
            ""
        );
    }
}
