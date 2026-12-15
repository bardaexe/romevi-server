// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! server.cfg quoting, escapes and comments; never executes its input.
use anyhow::bail;

pub(crate) fn words(line: &str) -> anyhow::Result<Vec<String>> {
    let mut result = Vec::new();
    let mut word = String::new();
    let mut quoted = None;
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(quote) = quoted {
            if ch == quote {
                quoted = None;
            } else if ch == '\\'
                && chars
                    .peek()
                    .is_some_and(|next| *next == quote || *next == '\\')
            {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            } else {
                word.push(ch);
            }
            continue;
        }
        if ch == '#' || (ch == '/' && chars.peek() == Some(&'/')) {
            break;
        }
        if ch == '"' || ch == '\'' {
            quoted = Some(ch);
            started = true;
        } else if ch.is_whitespace() {
            if started {
                result.push(std::mem::take(&mut word));
                started = false;
            }
        } else if ch == ';' {
            bail!("use one directive per line");
        } else {
            word.push(ch);
            started = true;
        }
    }
    if quoted.is_some() {
        bail!("unterminated quoted value");
    }
    if started {
        result.push(word);
    }
    Ok(result)
}
