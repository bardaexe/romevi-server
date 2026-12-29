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

/// What one console line came to.
pub(super) enum Step {
    /// It ran here.
    Ran(Flow),
    /// This line is for the resources' thread.
    ForResources(String),
}

/// Runs one console line.
pub(crate) fn execute(shared: &Arc<Hub>, line: &str) -> Flow {
    match step(shared, line) {
        Step::Ran(flow) => flow,
        Step::ForResources(line) => {
            forward(shared, &line);
            Flow::Continue
        }
    }
}

/// Runs one console line, unless it is for the resources' thread.
pub(super) fn step(shared: &Arc<Hub>, line: &str) -> Step {
    let line = line.trim();
    if line.is_empty() {
        return Step::Ran(Flow::Continue);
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
            return Step::Ran(Flow::Continue);
        }
        debug!("command", "console ran {}", unveiled(shared, line));
        if command.forward {
            return Step::ForResources(format!("{} {}", command.name, rest.join(" ")));
        }
        return Step::Ran(run(shared, command.name, rest));
    }
    let known = shared
        .console
        .read()
        .map(|c| c.commands.iter().any(|c| c.name == name))
        .unwrap_or(false);
    if known {
        return Step::ForResources(line.trim_start_matches('/').to_owned());
    }
    match closest(shared, name) {
        Some(near) => fail(&format!(
            "there is no command {name}; did you mean {near}? Type help for the list"
        )),
        None => fail(&format!(
            "there is no command {name}; type help for the list"
        )),
    }
    Step::Ran(Flow::Continue)
}

/// `line` as the log may have it: the value `set` gives a secret variable is left out, and so is
/// one written after the name of a secret setting, as if that were a command.
pub(crate) fn unveiled(shared: &Hub, line: &str) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        [command, name, value @ ..]
            if !value.is_empty() && builtin(command).is_some_and(|b| b.name == "set") =>
        {
            let value = value.join(" ");
            let seen = super::commands::shown(shared, name, &value);
            if seen == value {
                line.to_owned()
            } else {
                format!("{command} {name} {seen}")
            }
        }
        [name, _, ..]
            if super::REGISTRY
                .setting(name.trim_start_matches('/'))
                .is_some_and(|setting| setting.secret) =>
        {
            format!("{name} (hidden)")
        }
        _ => line.to_owned(),
    }
}

/// Whether `line` gives a secret its value, so that it is kept nowhere.
pub(super) fn holds_secret(shared: &Hub, line: &str) -> bool {
    unveiled(shared, line) != line
}

pub(super) fn forward(shared: &Hub, line: &str) {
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

/// The nearest command name to a mistyped one, if any is close.
fn closest(shared: &Hub, typed: &str) -> Option<String> {
    let names = command_names(shared).into_iter().map(|(name, _, _)| name);
    crate::config::closest(typed, names)
}
