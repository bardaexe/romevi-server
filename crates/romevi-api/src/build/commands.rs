// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's console commands.

use super::*;
use crate::{
    docs::{CommandNote, Loaded},
    facts::Facts,
    model::{self},
};
use romevi_script::CommandSpec;
use romevi_server::reference::ConsoleCommand;
use std::collections::BTreeMap;

pub(super) fn command_params(spec: &CommandSpec) -> Vec<model::CommandParam> {
    spec.params
        .iter()
        .map(|p| model::CommandParam {
            name: p.name.clone(),
            kind: format!("{:?}", p.kind).to_ascii_lowercase(),
            optional: p.optional,
            choices: p.choices.clone(),
            doc: p.help.clone().unwrap_or_default(),
        })
        .collect()
}

pub(super) fn commands(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> Vec<model::Command> {
    let notes = command_notes(facts, files, problems);
    let mut list: Vec<model::Command> = facts
        .commands
        .iter()
        .map(|command| console_command(facts, command, &notes))
        .collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

/// The `[[command]]` notes by command name, each with its file. A note for a name that is no
/// console command is a problem, and so is an example the command does not take.
fn command_notes<'a>(
    facts: &Facts,
    files: &'a [Loaded],
    problems: &mut Problems,
) -> BTreeMap<&'a str, (&'a CommandNote, &'a str)> {
    let notes: BTreeMap<&str, (&CommandNote, &str)> = files
        .iter()
        .flat_map(|file| {
            let notes = file.doc.command.iter();
            notes.map(|note| (note.name.as_str(), (note, file.path.as_str())))
        })
        .collect();
    for (name, (note, path)) in &notes {
        let Some(command) = facts.commands.iter().find(|c| c.name == *name) else {
            problems.add(format!(
                "{path}: a [[command]] note is for `{name}`, which is not a console command"
            ));
            continue;
        };
        let Some(example) = &note.example else {
            continue;
        };
        let checked = match example.split_once(' ') {
            Some((first, rest)) if first == *name => {
                command.spec.parse(name, rest, |_| true).map(drop)
            }
            _ => Err(format!("it does not begin with `{name}`")),
        };
        if let Err(why) = checked {
            problems.add(format!("{path}: `{example}` is no `{name}` line: {why}"));
        }
    }
    notes
}

/// One console command as the reference shows it, with what its note adds.
fn console_command(
    facts: &Facts,
    command: &ConsoleCommand,
    notes: &BTreeMap<&str, (&CommandNote, &str)>,
) -> model::Command {
    let mut contexts = vec!["console".to_owned()];
    if command.name != "quit" {
        contexts.push("resource".to_owned());
    }
    if facts.player_commands.contains(&command.name) {
        contexts.push("player".to_owned());
    }
    let note = notes.get(command.name);
    model::Command {
        id: format!("ref:command/{}", command.name),
        name: command.name.to_owned(),
        aliases: command.aliases.iter().map(|a| (*a).to_owned()).collect(),
        contexts,
        group: Some(command.group.to_owned()),
        summary: command.spec.help.clone().unwrap_or_default(),
        description: note.map_or_else(String::new, |(note, _)| note.description.trim().to_owned()),
        usage: command.spec.usage(command.name),
        params: command_params(&command.spec),
        options: command
            .spec
            .options
            .iter()
            .map(|o| model::CommandOption {
                name: o.name.clone(),
                value: o.value.clone(),
                doc: o.help.clone().unwrap_or_default(),
            })
            .collect(),
        ace: Some(format!("command.{}", command.name)),
        example: note.and_then(|(note, _)| note.example.clone()),
        see: note.map_or_else(Vec::new, |(note, _)| note.see.clone()),
        defined_in: note
            .map_or(command.defined_in.as_str(), |(_, path)| path)
            .to_owned(),
    }
}
