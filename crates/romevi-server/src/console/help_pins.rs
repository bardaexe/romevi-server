// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of the console's help (refactor stage S0): `help` with no resource commands, `help
//! <command>` for every command of the server's own, and each command's aliases and group, in
//! `docs/design/refactor/pins/console-help.txt`. The text is laid out here as [`super::help`]
//! prints it without colours (it prints straight to the terminal, so it cannot be read back);
//! what is pinned is every command, its usage, its words and their order. When a change is
//! meant, write the file again and commit it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-server --lib console::help_pins
//! ```

use super::builtins;
use crate::log::{self, Level};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/console-help.txt"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-server --lib console::help_pins";

/// Compare with the golden file, or write it when `ROMEVI_PIN_WRITE=1`.
fn golden(path: &str, write: &str, actual: &str) {
    if std::env::var("ROMEVI_PIN_WRITE").as_deref() == Ok("1") {
        std::fs::write(path, actual).unwrap_or_else(|e| panic!("writing {path}: {e}"));
        return;
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("reading {path}: {e}; write it with `{write}`"))
        .replace("\r\n", "\n");
    if expected == actual {
        return;
    }
    let (mut want, mut got) = (expected.lines(), actual.lines());
    for number in 1.. {
        let (a, b) = (want.next(), got.next());
        if a != b {
            panic!(
                "{path} differs at line {number}:\n  pinned: {a:?}\n  now:    {b:?}\n\
                 If the change is meant, run `{write}` and commit the file with the change."
            );
        }
    }
}

/// `help`: the server's commands by group (no resource has registered any).
fn full_help(out: &mut String) {
    let mut group = "";
    for b in builtins() {
        if b.group != group {
            group = b.group;
            out.push_str(&format!("\n{group}\n"));
        }
        let usage = b.spec.usage(b.name);
        out.push_str(&format!(
            "  {usage:<34}  {}\n",
            b.spec.help.as_deref().unwrap_or("")
        ));
    }
    out.push_str(
        "\nTab completes, → accepts a hint, ↑ goes back through history. help <command> explains one.\n",
    );
}

/// `help <command>`.
fn command_help(out: &mut String, name: &str) {
    let spec = &super::builtin(name).unwrap().spec;
    out.push_str(&format!("{}\n", spec.usage(name)));
    if let Some(text) = &spec.help {
        out.push_str(&format!("  {text}\n"));
    }
    for p in &spec.params {
        let extra = if p.choices.is_empty() {
            String::new()
        } else {
            format!(" ({})", p.choices.join(", "))
        };
        out.push_str(&format!(
            "  {:<12}  {}{extra}\n",
            p.name,
            p.help.as_deref().unwrap_or("")
        ));
    }
    for o in &spec.options {
        let flag = match &o.value {
            Some(v) => format!("--{} <{v}>", o.name),
            None => format!("--{}", o.name),
        };
        out.push_str(&format!(
            "  {flag:<12}  {}\n",
            o.help.as_deref().unwrap_or("")
        ));
    }
    if name == "verbosity" {
        for level in Level::ALL {
            out.push_str(&format!("  {:<12}  {}\n", level.name(), level.describe()));
        }
        out.push_str(&format!(
            "  topics: {}\n",
            log::TOPICS.map(|(t, _)| t).join(", ")
        ));
    }
}

#[test]
fn the_console_s_help_is_as_pinned() {
    let mut out = String::from("# help\n");
    full_help(&mut out);
    for b in builtins() {
        out.push_str(&format!("\n# help {}\n", b.name));
        command_help(&mut out, b.name);
    }
    out.push_str("\n# commands: name, group, aliases, run by the resource worker\n");
    for b in builtins() {
        out.push_str(&format!(
            "{} | {} | {} | {}\n",
            b.name,
            b.group,
            b.aliases.join(" "),
            if b.forward { "forwarded" } else { "here" }
        ));
    }
    golden(GOLDEN, WRITE, &out);
}
