// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Cutting one line of server.cfg (or of a file run with `exec`) into words.
//!
//! Words are separated by white space; `"..."` and `'...'` keep white space and comment marks
//! inside one word; `#` and `//` start a comment. Nothing is ever expanded or run: the words are
//! data for the directives. Existing server.cfg files rely on these rules, so they do not change.
use anyhow::bail;
use std::{iter::Peekable, str::Chars};

/// The words of `line`, in order. A blank or comment-only line gives none.
pub(crate) fn words(line: &str) -> anyhow::Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    // Set once a word has begun, so that `""` still counts as a (empty) word.
    let mut in_word = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' => {
                in_word = true;
                quoted(&mut chars, c, &mut word)?;
            }
            '#' => break,
            '/' if chars.peek() == Some(&'/') => break,
            ';' => bail!("use one directive per line"),
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            c => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Ok(words)
}

/// Reads a quoted part up to its closing `quote`, onto `word`. Only `\` before the same quote or
/// before another `\` escapes; any other backslash stays, so Windows paths need no doubling.
fn quoted(chars: &mut Peekable<Chars<'_>>, quote: char, word: &mut String) -> anyhow::Result<()> {
    while let Some(c) = chars.next() {
        if c == quote {
            return Ok(());
        }
        if c == '\\'
            && let Some(&next) = chars.peek()
            && (next == quote || next == '\\')
        {
            chars.next();
            word.push(next);
            continue;
        }
        word.push(c);
    }
    bail!("unterminated quoted value")
}
