// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A tokenizer of Lua 5.4 source: what `ingame/source.rs` reads an in-game function's text
//! with.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Name,
    Number,
    Text,
    Symbol,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

/// Lua's symbols of more than one character, longest first.
const SYMBOLS: [&str; 10] = ["...", "..", "==", "~=", "<=", ">=", "<<", ">>", "//", "::"];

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
/// sign). `3..x` is 3, then `..`.
fn number_end(bytes: &[u8], mut i: usize) -> usize {
    let hex = bytes[i..].starts_with(b"0x") || bytes[i..].starts_with(b"0X");
    i += 1;
    while i < bytes.len() {
        let exponent = match bytes[i - 1] {
            b'e' | b'E' => !hex,
            b'p' | b'P' => hex,
            _ => false,
        };
        if bytes[i].is_ascii_alphanumeric()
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
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    i = i.min(bytes.len());
    if bytes.get(i) == Some(&quote) {
        i += 1;
    }
    i
}

/// The words of Lua source, comments and spaces left out.
pub(crate) fn tokens(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        let start = i;
        if byte.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"--") {
            i = match long_bracket(bytes, i + 2) {
                Some(level) => long_end(bytes, i + 2, level),
                None => bytes[i..]
                    .iter()
                    .position(|b| *b == b'\n')
                    .map_or(bytes.len(), |n| i + n),
            };
            continue;
        }
        let kind = if byte.is_ascii_alphabetic() || byte == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            Kind::Name
        } else if byte.is_ascii_digit()
            || (byte == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            i = number_end(bytes, i);
            Kind::Number
        } else if byte == b'"' || byte == b'\'' {
            i = quoted_end(bytes, i);
            Kind::Text
        } else if let Some(level) = long_bracket(bytes, i) {
            i = long_end(bytes, i, level);
            Kind::Text
        } else {
            i += SYMBOLS
                .iter()
                .find(|symbol| bytes[i..].starts_with(symbol.as_bytes()))
                .map_or_else(
                    // One character, whole even when it is not ASCII.
                    || source[i..].chars().next().map_or(1, char::len_utf8),
                    |symbol| symbol.len(),
                );
            Kind::Symbol
        };
        out.push(Token {
            kind,
            start,
            end: i.min(bytes.len()),
        });
    }
    out
}
