// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Writing LuaLS annotations: identifiers, comments, words and types.

use crate::docs::{Example, Param, Return};
use std::fmt::Write;

pub(super) const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

pub(super) fn identifier(name: &str) -> String {
    let mut text: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if text.is_empty() || text.starts_with(|c: char| c.is_ascii_digit()) {
        text.insert(0, '_');
    }
    if KEYWORDS.contains(&text.as_str()) {
        text.push('_');
    }
    text
}

/// Without spaces at the ends of lines (a field or parameter without words leaves one).
pub(super) fn tidy(out: String) -> String {
    let mut tidy: String = out
        .lines()
        .map(|line| format!("{}\n", line.trim_end()))
        .collect();
    if tidy.is_empty() {
        tidy.push('\n');
    }
    tidy
}

/// Text as `---` comment lines.
pub(super) fn comment(out: &mut String, text: &str) {
    for line in text.trim().lines() {
        let _ = writeln!(out, "---{}", line.trim_end());
    }
}

pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of an entry, as `---` lines: its summary, description, examples and `see`.
pub(super) fn words(
    out: &mut String,
    summary: &str,
    description: &str,
    examples: &[Example],
    see: &[String],
) {
    comment(out, summary);
    if !description.is_empty() {
        out.push_str("---\n");
        comment(out, description);
    }
    for example in examples {
        let _ = writeln!(out, "---\n---**{}**\n---```lua", one_line(&example.title));
        comment(out, &example.lua);
        out.push_str("---```\n");
    }
    if !see.is_empty() {
        let _ = writeln!(out, "---\n---See: {}", see.join(", "));
    }
}

/// A line, without the space an empty doc leaves at its end.
pub(super) fn push_line(out: &mut String, line: String) {
    out.push_str(line.trim_end());
    out.push('\n');
}

/// `---@param` and `---@return` lines; the parameters' names, for the definition.
pub(super) fn typed(out: &mut String, params: &[Param], returns: &[Return]) -> Vec<String> {
    let mut names = Vec::new();
    for param in params {
        if param.variadic {
            push_line(
                out,
                format!("---@param ... {} {}", param.kind, one_line(&param.doc)),
            );
            names.push("...".to_owned());
        } else {
            let name = identifier(&param.name);
            push_line(
                out,
                format!(
                    "---@param {name}{} {} {}",
                    if param.optional { "?" } else { "" },
                    param.kind,
                    one_line(&param.doc)
                ),
            );
            names.push(name);
        }
    }
    for value in returns {
        push_line(
            out,
            format!(
                "---@return {}{} {}",
                value.kind,
                value
                    .name
                    .as_deref()
                    .map(|n| format!(" {}", identifier(n)))
                    .unwrap_or_default(),
                if value.doc.is_empty() {
                    String::new()
                } else {
                    format!("# {}", one_line(&value.doc))
                }
            ),
        );
    }
    names
}

/// A `fun(...)` type of these parameters and results.
pub(super) fn fun_type(params: &[Param], returns: &[String]) -> String {
    let params: Vec<String> = params
        .iter()
        .map(|p| {
            if p.variadic {
                format!("...: {}", p.kind)
            } else {
                format!(
                    "{}{}: {}",
                    identifier(&p.name),
                    if p.optional { "?" } else { "" },
                    p.kind
                )
            }
        })
        .collect();
    let mut text = format!("fun({})", params.join(", "));
    if !returns.is_empty() {
        text.push_str(": ");
        text.push_str(&returns.join(", "));
    }
    text
}
