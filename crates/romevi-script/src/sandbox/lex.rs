// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A tokenizer of Pluto source, which holds Lua's: what `ingame/source.rs` finds an in-game
//! function's text with, and `failure.rs` a keyword in a line. The words and symbols Pluto adds
//! are here too; `romevi-api` writes them for the editor (`tools/vscode/data/pluto-tokens.json`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Name,
    Number,
    Text,
    Symbol,
}

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

/// Pluto's keywords that compatible mode makes plain names.
pub const KEYWORDS: [&str; 7] = [
    "class", "continue", "enum", "export", "new", "parent", "switch",
];
/// The symbols of more than one character that Pluto's lexer (`llex.cpp`) adds to Lua's,
/// longest first. `?.` and `?:` are not among them: they are a `?` and what follows it.
pub const PLUTO_SYMBOLS: [&str; 22] = [
    "<<=", ">>=", "//=", "..=", "??=", "**=", "<=>", "!=", "**", "??", ":=", "->", "|>", "++",
    "+=", "-=", "*=", "/=", "%=", "^=", "|=", "&=",
];
/// Lua's symbols of more than one character, longest first.
const LUA_SYMBOLS: [&str; 10] = ["...", "..", "==", "~=", "<=", ">=", "<<", ">>", "//", "::"];

/// How long the symbol at the start of `rest` is: the longest one that fits, else one character
/// (whole even when it is not ASCII).
fn symbol_length(rest: &str) -> usize {
    PLUTO_SYMBOLS
        .iter()
        .chain(&LUA_SYMBOLS)
        .filter(|symbol| rest.starts_with(**symbol))
        .map(|symbol| symbol.len())
        .max()
        .unwrap_or_else(|| rest.chars().next().map_or(1, char::len_utf8))
}

/// Whether a name may hold `byte`: Pluto takes every byte of a character that is not ASCII.
fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// `[[`, `[=[`…: how many `=` a long bracket at `at` has.
fn long_bracket(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let level = bytes[at + 1..].iter().take_while(|b| **b == b'=').count();
    (bytes.get(at + 1 + level) == Some(&b'[')).then_some(level)
}

/// Where the long bracket of `level` opened at `at` ends (past its closing bracket).
fn long_end(bytes: &[u8], at: usize, level: usize) -> usize {
    let mut i = at + level + 2;
    while i < bytes.len() {
        if bytes[i] == b']'
            && bytes[i + 1..].iter().take_while(|b| **b == b'=').count() >= level
            && bytes.get(i + 1 + level) == Some(&b']')
        {
            return i + level + 2;
        }
        i += 1;
    }
    bytes.len()
}

/// Where the number starting at `i` ends: digits, hex, fractions and exponents (with their
/// sign), with `_` between digits. `3..x` is 3, then `..`.
fn number_end(bytes: &[u8], mut i: usize) -> usize {
    let hex = bytes[i..].starts_with(b"0x") || bytes[i..].starts_with(b"0X");
    i += 1;
    while i < bytes.len() {
        let exponent = match bytes[i - 1] {
            b'e' | b'E' => !hex,
            b'p' | b'P' => hex,
            _ => false,
        };
        if in_name(bytes[i])
            || (bytes[i] == b'.' && bytes.get(i + 1) != Some(&b'.'))
            || (matches!(bytes[i], b'+' | b'-') && exponent)
        {
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// Where the quoted string starting at `i` ends: past its closing quote, or at the line's end.
fn quoted_end(bytes: &[u8], mut i: usize) -> usize {
    let quote = bytes[i];
    i += 1;
    while i < bytes.len() && bytes[i] != quote && bytes[i] != b'\n' {
        i = if bytes[i] == b'\\' {
            escape_end(bytes, i)
        } else {
            i + 1
        };
    }
    i = i.min(bytes.len());
    if bytes.get(i) == Some(&quote) {
        i += 1;
    }
    i
}

/// Where the escape whose backslash is at `i` ends: past the character after it, a line's end
/// included; `\z` takes every space after it.
fn escape_end(bytes: &[u8], i: usize) -> usize {
    match bytes.get(i + 1) {
        Some(b'z') => {
            let spaces = bytes[i + 2..]
                .iter()
                .take_while(|b| b.is_ascii_whitespace());
            i + 2 + spaces.count()
        }
        Some(b'\r') if bytes.get(i + 2) == Some(&b'\n') => i + 3,
        _ => i + 2,
    }
}

/// Where the interpolated string whose quote is at `quote` ends (`$"a {b} c"`): the words of
/// each `{ ... }` are read as words, so quotes in them end nothing.
fn interpolated_end(source: &str, quote: usize) -> usize {
    let bytes = source.as_bytes();
    let mut i = quote + 1;
    while i < bytes.len() && bytes[i] != b'\n' {
        match bytes[i] {
            byte if byte == bytes[quote] => return i + 1,
            b'\\' => i = escape_end(bytes, i),
            b'{' => {
                i += 1;
                while let Some(token) = next_token(source, i) {
                    i = token.end;
                    if &source[token.start..token.end] == "}" {
                        break;
                    }
                }
            }
            _ => i += 1,
        }
    }
    i.min(bytes.len())
}

/// Where the comment whose `--` is at `i` ends: past its long bracket, or at the line's end.
fn comment_end(bytes: &[u8], i: usize) -> usize {
    match long_bracket(bytes, i + 2) {
        Some(level) => long_end(bytes, i + 2, level),
        None => bytes[i..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |n| i + n),
    }
}

/// Past the spaces and comments from `i` on.
fn skip_blank(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
        } else if bytes[i..].starts_with(b"--") {
            i = comment_end(bytes, i);
        } else {
            break;
        }
    }
    i
}

/// The first word at or after `from`, comments and spaces skipped.
fn next_token(source: &str, from: usize) -> Option<Token> {
    let bytes = source.as_bytes();
    let start = skip_blank(bytes, from);
    let byte = *bytes.get(start)?;
    let next = bytes.get(start + 1);
    let (kind, end) =
        if byte.is_ascii_digit() || (byte == b'.' && next.is_some_and(u8::is_ascii_digit)) {
            (Kind::Number, number_end(bytes, start))
        } else if in_name(byte) {
            let length = bytes[start..].iter().take_while(|b| in_name(**b)).count();
            (Kind::Name, start + length)
        } else if byte == b'"' || byte == b'\'' {
            (Kind::Text, quoted_end(bytes, start))
        } else if byte == b'$' && matches!(next, Some(b'"' | b'\'')) {
            (Kind::Text, interpolated_end(source, start + 1))
        } else if let Some(level) = long_bracket(bytes, start) {
            (Kind::Text, long_end(bytes, start, level))
        } else {
            (Kind::Symbol, start + symbol_length(&source[start..]))
        };
    Some(Token {
        kind,
        start,
        end: end.min(bytes.len()),
    })
}

/// The words of Pluto source, comments and spaces left out.
pub fn tokens(source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(token) = next_token(source, at) {
        at = token.end;
        out.push(token);
    }
    out
}

/// The comments of Pluto source, each from its `--` to its end.
pub fn comments(source: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        let token = next_token(source, at);
        let until = token.map_or(bytes.len(), |token| token.start);
        while at < until {
            if bytes[at..].starts_with(b"--") {
                let end = comment_end(bytes, at);
                found.push((at, end));
                at = end;
            } else {
                at += 1;
            }
        }
        match token {
            Some(token) => at = token.end,
            None => return found,
        }
    }
}

/// The first of [`KEYWORDS`] that `line` uses as a word of its own: not a field (`a.new`,
/// `a:new()`) nor a table's key (`{ new = 1 }`).
pub(crate) fn keyword_in(line: &str) -> Option<&'static str> {
    let words = tokens(line);
    let text = |index: usize| {
        words
            .get(index)
            .map_or("", |token| &line[token.start..token.end])
    };
    (0..words.len()).find_map(|at| {
        let word = *KEYWORDS.iter().find(|word| **word == text(at))?;
        let before = at.checked_sub(1).map_or("", text);
        let field = matches!(before, "." | ":");
        let key = text(at + 1) == "=" && matches!(before, "{" | "," | ";");
        (!field && !key).then_some(word)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(source: &str) -> Vec<&str> {
        tokens(source)
            .iter()
            .map(|token| &source[token.start..token.end])
            .collect()
    }

    #[test]
    fn pluto_s_symbols_numbers_and_names_are_whole() {
        let cases: [(&str, &[&str]); 8] = [
            ("a != b <=> c", &["a", "!=", "b", "<=>", "c"]),
            (
                "c ** 2 ?? d //= 1",
                &["c", "**", "2", "??", "d", "//=", "1"],
            ),
            ("|a| -> a?.b", &["|", "a", "|", "->", "a", "?", ".", "b"]),
            ("c ? .5 : 1", &["c", "?", ".5", ":", "1"]),
            (
                "1_000 0b101 0xFFp-2 3..x",
                &["1_000", "0b101", "0xFFp-2", "3", "..", "x"],
            ),
            ("né = 1", &["né", "=", "1"]),
            ("$name.x('y')", &["$", "name", ".", "x", "(", "'y'", ")"]),
            ("a --[[ x ]] b -- end\nc", &["a", "b", "c"]),
        ];
        for (source, expected) in cases {
            assert_eq!(words(source), expected, "{source}");
        }
    }

    #[test]
    fn an_interpolated_string_is_one_word_whatever_its_braces_hold() {
        let text = r#"$"a {f("}", '"')} b \" {x}" .. y"#;
        assert_eq!(words(text), [r#"$"a {f("}", '"')} b \" {x}""#, "..", "y"]);
        assert_eq!(words("'a\\z\n  b' c"), ["'a\\z\n  b'", "c"]);
        // Unfinished text ends with the line or the source, never past it.
        assert_eq!(words("$'a {b"), ["$'a {b"]);
        assert_eq!(words("'a\nb"), ["'a", "b"]);
    }

    #[test]
    fn comments_are_found_and_what_looks_like_one_in_a_string_is_not() {
        let source = "a = '--x' -- one\n--[[ two\nlines ]] b = 1 --three";
        let found: Vec<&str> = comments(source)
            .into_iter()
            .map(|(from, to)| &source[from..to])
            .collect();
        assert_eq!(found, ["-- one", "--[[ two\nlines ]]", "--three"]);
    }

    #[test]
    fn a_keyword_is_found_where_it_is_a_word_of_its_own() {
        assert_eq!(keyword_in("local class = 1"), Some("class"));
        assert_eq!(keyword_in("new(1)"), Some("new"));
        let fields = "a.new(1) b:class() t = { new = 1, class = 2 }";
        assert_eq!(keyword_in(fields), None);
        assert_eq!(keyword_in("print('class') -- new"), None);
    }
}
