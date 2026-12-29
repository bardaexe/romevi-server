// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console as the portal's panel uses it. The panel has checked the right `console` before a
//! line comes here. What the owner keeps for the server's own machine (`changed_here_only`) stays
//! as it is, also when a file of the folder is applied with `exec`.
use std::{thread, time::Duration};

use super::commands::{builtin, live_settings_of};
use super::operate::{Operate, Operator, Way};
use crate::app::panel::{Console, Ran, changed_here_only};

/// How long the server goes on after a line that closes it, so that the answer reaches the portal.
const ANSWER_FIRST: Duration = Duration::from_secs(1);

/// The refusal of a line that changes what is kept for the server's machine.
const KEPT_HERE: &str =
    "this setting is changed on the server's machine only, never from the portal";

impl Console for Operate {
    fn run(&self, who: &str, line: &str) -> Ran {
        if self.reaches_kept(line) {
            return Ran {
                ok: false,
                lines: vec![KEPT_HERE.to_owned()],
            };
        }
        let answer = Operate::run(self, &Operator::new(who, Way::Panel), line);
        if answer.closes {
            let operate = self.clone();
            thread::spawn(move || {
                thread::sleep(ANSWER_FIRST);
                operate.close();
            });
        }
        Ran {
            ok: answer.ok,
            lines: answer.lines,
        }
    }
}

impl Operate {
    /// Whether `line` would change a setting of [`changed_here_only`]: by name, or with a file
    /// that has one.
    fn reaches_kept(&self, line: &str) -> bool {
        let mut words = line.split_whitespace();
        let Some(command) = words.next().and_then(builtin) else {
            return false;
        };
        // Alone, `set <name>` only shows it.
        match (command.name, words.next(), words.next()) {
            ("set", Some(name), Some(_)) | ("unset", Some(name), _) => changed_here_only(name),
            ("exec", Some(file), _) => self
                .hub()
                .is_some_and(|hub| live_settings_of(&hub, file).any(changed_here_only)),
            _ => false,
        }
    }
}

#[cfg(test)]
#[path = "from_panel_tests.rs"]
mod tests;
