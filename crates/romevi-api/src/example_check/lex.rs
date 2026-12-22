// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A script as tokens (the runtime's own lexer, `romevi_script::lex`), its blocks, a call's
//! arguments and the names a chunk declares.

use super::*;
use romevi_script::lex::{self as script, Kind};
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

/// The tokens of `code`, and its comments (without their `--`) with their lines.
pub(super) fn lex(code: &str) -> (Vec<Token>, Vec<(usize, String)>) {
    let line = |at: usize| 1 + code[..at].matches('\n').count();
    let tokens = script::tokens(code)
        .into_iter()
        .map(|token| {
            let written = &code[token.start..token.end];
            let (kind, text) = match token.kind {
                Kind::Name => (TokenKind::Name, written.to_owned()),
                Kind::Number => (TokenKind::Num, written.to_owned()),
                Kind::Symbol => (TokenKind::Sym, written.to_owned()),
                Kind::Text => (TokenKind::Str, string_text(written)),
            };
            Token {
                kind,
                text,
                line: line(token.start),
            }
        })
        .collect();
    let comments = script::comments(code)
        .into_iter()
        .map(|(from, to)| (line(from), long_text(&code[from + 2..to]).to_owned()))
        .collect();
    (tokens, comments)
}

/// What is inside a long bracket (`[==[ ... ]==]`), or all of `written` when it is not one.
fn long_text(written: &str) -> &str {
    let level = written
        .strip_prefix('[')
        .map(|rest| rest.bytes().take_while(|byte| *byte == b'=').count());
    let bracket = level.map(|level| level + 2);
    match bracket {
        Some(bracket) if written[bracket - 1..].starts_with('[') => {
            let end = written.len().saturating_sub(bracket).max(bracket);
            written.get(bracket..end).unwrap_or_default()
        }
        _ => written,
    }
}

/// What a string holds: its escapes are taken as the character they escape.
fn string_text(written: &str) -> String {
    let quoted = written.trim_start_matches('$');
    let Some(quote) = quoted.chars().next().filter(|first| *first != '[') else {
        return long_text(quoted).to_owned();
    };
    let inner = quoted[1..].strip_suffix(quote).unwrap_or(&quoted[1..]);
    let mut text = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(next) = chars.next() {
        text.extend(if next == '\\' {
            chars.next()
        } else {
            Some(next)
        });
    }
    text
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
