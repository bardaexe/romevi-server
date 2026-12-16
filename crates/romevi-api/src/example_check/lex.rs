// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Lua, as tokens: the lexer, blocks, a call's arguments and the names a chunk declares.

use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    Name,
    Str,
    Num,
    Sym,
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) text: String,
    pub(super) line: usize,
}

impl Token {
    pub(super) fn is(&self, kind: TokenKind, text: &str) -> bool {
        self.kind == kind && self.text == text
    }
    pub(super) fn sym(&self, text: &str) -> bool {
        self.is(TokenKind::Sym, text)
    }
    pub(super) fn word(&self, text: &str) -> bool {
        self.is(TokenKind::Name, text)
    }
}

/// `[`, any number of `=`, `[` at `at`: the level and where the text starts.
pub(super) fn long_open(c: &[char], at: usize) -> Option<(usize, usize)> {
    if c.get(at) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while c.get(at + 1 + level) == Some(&'=') {
        level += 1;
    }
    (c.get(at + 1 + level) == Some(&'[')).then_some((level, at + 2 + level))
}

/// A long string's or comment's text from `from` to its `]==]`: the text, where it ends, its
/// line breaks.
pub(super) fn long_body(c: &[char], from: usize, level: usize) -> (String, usize, usize) {
    let mut at = from;
    while at < c.len() {
        if c[at] == ']'
            && (1..=level).all(|n| c.get(at + n) == Some(&'='))
            && c.get(at + level + 1) == Some(&']')
        {
            let text: String = c[from..at].iter().collect();
            let lines = text.matches('\n').count();
            return (text, at + level + 2, lines);
        }
        at += 1;
    }
    let text: String = c[from..].iter().collect();
    let lines = text.matches('\n').count();
    (text, c.len(), lines)
}

/// Lua's symbols of two characters; every other symbol is one character, or `...`.
const TWO_CHARACTER_SYMBOLS: [&str; 9] = ["..", "==", "~=", "<=", ">=", "//", "::", "<<", ">>"];
/// The one symbol of three characters.
const ELLIPSIS: &str = "...";
/// How many characters `TWO_CHARACTER_SYMBOLS` have.
const TWO_CHARACTERS: usize = 2;

/// The tokens of `code`, and its comments with their lines.
pub(super) fn lex(code: &str) -> (Vec<Token>, Vec<(usize, String)>) {
    let chars: Vec<char> = code.chars().collect();
    let (mut tokens, mut comments) = (Vec::new(), Vec::new());
    let (mut i, mut line) = (0, 1);
    let push = |tokens: &mut Vec<Token>, kind, text: String, line| {
        tokens.push(Token { kind, text, line });
    };
    while i < chars.len() {
        let character = chars[i];
        if character == '\n' {
            line += 1;
            i += 1;
        } else if character.is_whitespace() {
            i += 1;
        } else if character == '-' && chars.get(i + 1) == Some(&'-') {
            let (text, end, lines) = comment(&chars, i + 2);
            comments.push((line, text));
            line += lines;
            i = end;
        } else if let Some((level, from)) = long_open(&chars, i) {
            let (text, end, lines) = long_body(&chars, from, level);
            push(&mut tokens, TokenKind::Str, text, line);
            line += lines;
            i = end;
        } else if character == '\'' || character == '"' {
            let (text, end, lines) = quoted(&chars, i);
            push(&mut tokens, TokenKind::Str, text, line);
            line += lines;
            i = end;
        } else if character.is_ascii_digit()
            || (character == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            i = number_end(&chars, i);
            let number = chars[start..i].iter().collect();
            push(&mut tokens, TokenKind::Num, number, line);
        } else if character.is_alphabetic() || character == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            push(
                &mut tokens,
                TokenKind::Name,
                chars[start..i].iter().collect(),
                line,
            );
        } else {
            let text = symbol(&chars, i);
            i += text.chars().count();
            push(&mut tokens, TokenKind::Sym, text, line);
        }
    }
    (tokens, comments)
}

/// The comment whose text starts at `from` (after its `--`): the text, where it ends, its line
/// breaks. A short comment runs to the end of its line, and its line break is not its own.
fn comment(chars: &[char], from: usize) -> (String, usize, usize) {
    if let Some((level, start)) = long_open(chars, from) {
        return long_body(chars, start, level);
    }
    let mut end = from;
    while end < chars.len() && chars[end] != '\n' {
        end += 1;
    }
    (chars[from..end].iter().collect(), end, 0)
}

/// The quoted string whose quote is at `start`: its text (escapes taken as the character they
/// escape), where it ends, its line breaks.
fn quoted(chars: &[char], start: usize) -> (String, usize, usize) {
    let quote = chars[start];
    let mut text = String::new();
    let mut lines = 0;
    let mut i = start + 1;
    while i < chars.len() && chars[i] != quote {
        if chars[i] == '\\' && i + 1 < chars.len() {
            i += 1;
        }
        if chars[i] == '\n' {
            lines += 1;
        }
        text.push(chars[i]);
        i += 1;
    }
    (text, i + 1, lines)
}

/// The symbol at `at`: `...`, one of two characters, or the one character.
fn symbol(chars: &[char], at: usize) -> String {
    let three: String = chars[at..(at + ELLIPSIS.len()).min(chars.len())]
        .iter()
        .collect();
    let two: String = chars[at..(at + TWO_CHARACTERS).min(chars.len())]
        .iter()
        .collect();
    if three == ELLIPSIS {
        three
    } else if TWO_CHARACTER_SYMBOLS.contains(&two.as_str()) {
        two
    } else {
        chars[at].to_string()
    }
}

/// Where the number starting at `start` of `chars` ends: digits, letters, `.`, `_`, and a sign
/// after an exponent (`e`, or `p` in hex).
fn number_end(chars: &[char], start: usize) -> usize {
    let hex = chars[start] == '0' && matches!(chars.get(start + 1), Some('x' | 'X'));
    let exponent = if hex { ['p', 'P'] } else { ['e', 'E'] };
    let mut end = start + 1;
    while end < chars.len() {
        let next = chars[end];
        let signed = (next == '+' || next == '-') && exponent.contains(&chars[end - 1]);
        if !(next.is_ascii_alphanumeric() || next == '.' || next == '_' || signed) {
            break;
        }
        end += 1;
    }
    end
}

/// Where the block a `function`, `if`, `do` or `repeat` at `start` opens ends.
pub(super) fn block_end(tokens: &[Token], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, token) in tokens.iter().enumerate().skip(start) {
        if token.kind != TokenKind::Name {
            continue;
        }
        match token.text.as_str() {
            "function" | "if" | "do" | "repeat" => depth += 1,
            "end" | "until" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The arguments of the call whose `(` is at `open`: each one's tokens, `start..end`.
pub(super) fn call_args(tokens: &[Token], open: usize) -> Option<Vec<(usize, usize)>> {
    if !tokens.get(open)?.sym("(") {
        return None;
    }
    let (mut depth, mut block) = (0usize, 0usize);
    let mut args = Vec::new();
    let mut start = open + 1;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match (token.kind, token.text.as_str()) {
            (TokenKind::Sym, "(" | "{" | "[") => depth += 1,
            (TokenKind::Sym, ")" | "}" | "]") => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    if at > start || !args.is_empty() {
                        args.push((start, at));
                    }
                    return Some(args);
                }
            }
            (TokenKind::Sym, ",") if depth == 1 && block == 0 => {
                args.push((start, at));
                start = at + 1;
            }
            (TokenKind::Name, "function" | "if" | "do" | "repeat") => block += 1,
            (TokenKind::Name, "end" | "until") => block = block.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// The names `local`, function parameters and `for` declare from `tokens[from..to]`.
pub(super) fn declared(tokens: &[Token], keep: impl Fn(usize) -> bool) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let name_at = |at: usize| {
        tokens
            .get(at)
            .filter(|t| t.kind == TokenKind::Name && !KEYWORDS.contains(&t.text.as_str()))
            .map(|t| t.text.clone())
    };
    for at in 0..tokens.len() {
        if !keep(at) {
            continue;
        }
        let token = &tokens[at];
        if token.word("local") {
            if tokens.get(at + 1).is_some_and(|t| t.word("function")) {
                names.extend(name_at(at + 2));
                continue;
            }
            let mut j = at + 1;
            while let Some(name) = name_at(j) {
                names.insert(name);
                j += 1;
                if tokens.get(j).is_some_and(|t| t.sym("<")) {
                    j += 3;
                }
                if !tokens.get(j).is_some_and(|t| t.sym(",")) {
                    break;
                }
                j += 1;
            }
        } else if token.word("function") {
            let mut j = at + 1;
            while tokens.get(j).is_some_and(|t| !t.sym("(")) {
                if tokens[j].sym(":") {
                    names.insert("self".to_owned());
                }
                j += 1;
            }
            j += 1;
            while let Some(t) = tokens.get(j) {
                if t.sym(")") {
                    break;
                }
                names.extend(name_at(j));
                j += 1;
            }
        } else if token.word("for") {
            let mut j = at + 1;
            while let Some(t) = tokens.get(j) {
                if t.sym("=") || t.word("in") {
                    break;
                }
                names.extend(name_at(j));
                j += 1;
            }
        }
    }
    names
}
