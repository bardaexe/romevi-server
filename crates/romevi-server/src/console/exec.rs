// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Running one console line: the server's own command, or one a resource registered.
use super::{
    Flow,
    commands::{builtin, builtins, run},
    paint::fail,
};
use crate::app::Hub;
use romevi_script::CommandSpec;
use std::sync::Arc;

/// A command's description: the server's own, or what a resource registered.
pub(crate) fn spec_of(shared: &Hub, name: &str) -> Option<(String, CommandSpec)> {
    if let Some(b) = builtin(name) {
        return Some((b.name.to_owned(), b.spec.clone()));
    }
    let name = name.trim_start_matches('/');
    let catalog = shared.console.read().ok()?;
    let command = catalog.commands.iter().find(|c| c.name == name)?;
    Some((
        command.name.clone(),
        command.spec.clone().unwrap_or_default(),
    ))
}

/// Runs one console line.
pub(crate) fn execute(shared: &Arc<Hub>, line: &str) -> Flow {
    let line = line.trim();
    if line.is_empty() {
        return Flow::Continue;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let name = words[0].trim_start_matches('/');
    let rest = &words[1..];
    if let Some(command) = builtin(name) {
        if let Err(why) = command
            .spec
            .parse(command.name, &rest.join(" "), |id| player_here(shared, id))
        {
            fail(&why);
            return Flow::Continue;
        }
        debug!("command", "console ran {line}");
        if command.forward {
            forward(shared, &format!("{} {}", command.name, rest.join(" ")));
            return Flow::Continue;
        }
        return run(shared, command.name, rest);
    }
    let known = shared
        .console
        .read()
        .map(|c| c.commands.iter().any(|c| c.name == name))
        .unwrap_or(false);
    if known {
        forward(shared, line.trim_start_matches('/'));
    } else {
        match closest(shared, name) {
            Some(near) => fail(&format!(
                "there is no command {name}; did you mean {near}? Type help for the list"
            )),
            None => fail(&format!(
                "there is no command {name}; type help for the list"
            )),
        }
    }
    Flow::Continue
}

fn forward(shared: &Hub, line: &str) {
    match shared.resources.get() {
        Some(service) if service.console(line.trim().to_owned()) => {}
        Some(_) => fail("the resources are busy; try again in a moment"),
        None => fail("resources are not running on this server"),
    }
}

fn player_here(shared: &Hub, id: u64) -> bool {
    let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
    lobby
        .seats
        .get(&romevi_session::PlayerId::new(id))
        .is_some_and(|seat| seat.left.is_none())
}

/// Every command name the console knows: the server's and the resources'.
pub(crate) fn command_names(shared: &Hub) -> Vec<(String, Option<String>, bool)> {
    let mut names: Vec<(String, Option<String>, bool)> = builtins()
        .iter()
        .map(|b| (b.name.to_owned(), b.spec.help.clone(), false))
        .collect();
    if let Ok(catalog) = shared.console.read() {
        for command in &catalog.commands {
            if builtin(&command.name).is_none() {
                let help = command
                    .spec
                    .as_ref()
                    .and_then(|s| s.help.clone())
                    .unwrap_or_else(|| format!("from {}", command.resource));
                names.push((command.name.clone(), Some(help), true));
            }
        }
    }
    names
}

/// A mistyped name at most this many edits from a command's name is close to it.
const CLOSE_EDITS: usize = 2;
/// A longer name is close at one edit for every this many of its letters.
const LETTERS_PER_EDIT: usize = 4;

/// The nearest command name to a mistyped one, if any is close.
fn closest(shared: &Hub, typed: &str) -> Option<String> {
    let typed = typed.to_ascii_lowercase();
    command_names(shared)
        .into_iter()
        .map(|(name, _, _)| (distance(&typed, &name), name))
        .filter(|(edits, name)| *edits <= CLOSE_EDITS.max(name.len() / LETTERS_PER_EDIT))
        .min()
        .map(|(_, name)| name)
}

pub(super) fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}
