// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's console commands and the server.cfg directives.

use super::*;
use crate::{
    docs::{Directive, Loaded, Param},
    facts::Facts,
    model::{self},
};
use romevi_script::CommandSpec;
use romevi_server::reference::{self, ConsoleCommand};
use std::collections::{BTreeMap, BTreeSet};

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

pub(super) fn directive_params(args: &[Param]) -> Vec<model::CommandParam> {
    args.iter()
        .map(|p| model::CommandParam {
            name: p.name.clone(),
            kind: p.kind.clone(),
            optional: p.optional,
            choices: Vec::new(),
            doc: p.doc.clone(),
        })
        .collect()
}

pub(super) fn directive_usage(name: &str, args: &[Param]) -> String {
    let mut usage = name.to_owned();
    for arg in args {
        if arg.optional {
            usage.push_str(&format!(" [{}]", arg.name));
        } else {
            usage.push_str(&format!(" <{}>", arg.name));
        }
    }
    usage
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
    let mut documented = BTreeSet::new();
    for file in files {
        for doc in &file.doc.directive {
            documented.insert(doc.name.clone());
            check_directive(facts, file, doc, problems);
            add_directive(facts, file, doc, &mut list);
        }
    }
    for name in &facts.directives {
        if !documented.contains(name) {
            problems.add(format!(
                "server.cfg reads `{name}` lines, which no [[directive]] describes: add it to \
                 crates/romevi-server/src/config.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

/// The `[[command]]` notes by command name: the note's words and its file. A note for a name
/// that is no console command is a problem.
fn command_notes<'a>(
    facts: &Facts,
    files: &'a [Loaded],
    problems: &mut Problems,
) -> BTreeMap<&'a str, (&'a str, &'a str)> {
    let notes: BTreeMap<&str, (&str, &str)> = files
        .iter()
        .flat_map(|f| {
            f.doc
                .command
                .iter()
                .map(move |c| (c.name.as_str(), (c.description.as_str(), f.path.as_str())))
        })
        .collect();
    for name in notes.keys() {
        if !facts.commands.iter().any(|c| c.name == *name) {
            problems.add(format!(
                "a [[command]] note is for `{name}`, which is not a console command"
            ));
        }
    }
    notes
}

/// One console command as the reference shows it, with its note's words.
fn console_command(
    facts: &Facts,
    command: &ConsoleCommand,
    notes: &BTreeMap<&str, (&str, &str)>,
) -> model::Command {
    let mut contexts = vec!["console".to_owned()];
    if command.name != "quit" {
        contexts.push("resource".to_owned());
    }
    if facts.player_commands.contains(&command.name) {
        contexts.push("player".to_owned());
    }
    let (description, defined_in) = notes
        .get(command.name)
        .map_or(("", command.defined_in.as_str()), |(words, path)| {
            (*words, *path)
        });
    model::Command {
        id: format!("ref:command/{}", command.name),
        name: command.name.to_owned(),
        aliases: command.aliases.iter().map(|a| (*a).to_owned()).collect(),
        contexts,
        group: Some(command.group.to_owned()),
        summary: command.spec.help.clone().unwrap_or_default(),
        description: description.trim().to_owned(),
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
        status: "active".into(),
        default: None,
        live: true,
        console: None,
        example: None,
        see: Vec::new(),
        defined_in: defined_in.to_owned(),
    }
}

/// A `[[directive]]` against the code: server.cfg reads it, its console command exists, and
/// server.cfg takes (or refuses, as it says) its example.
fn check_directive(facts: &Facts, file: &Loaded, doc: &Directive, problems: &mut Problems) {
    if !facts.directives.contains(&doc.name) {
        problems.add(format!(
            "{}: server.cfg line `{}` is described, but server.cfg does not read it",
            file.path, doc.name
        ));
    }
    if let Some(console) = &doc.console
        && !facts.commands.iter().any(|c| c.name == console)
    {
        problems.add(format!(
            "{}: `{}` names console command `{console}`, which does not exist",
            file.path, doc.name
        ));
    }
    if doc.check {
        let checked = reference::check_config_line(&doc.example);
        match (doc.status.as_str(), checked) {
            ("refused", Ok(())) => problems.add(format!(
                "{}: `{}` is said to be refused, but server.cfg takes `{}`",
                file.path, doc.name, doc.example
            )),
            ("refused", Err(_)) | (_, Ok(())) => {}
            (_, Err(why)) => problems.add(format!(
                "{}: server.cfg refuses the example of `{}` (`{}`): {why:#}",
                file.path, doc.name, doc.example
            )),
        }
    }
}

/// A `[[directive]]` into the list: merged into the console command of its name, or a command of
/// its own that only server.cfg has.
fn add_directive(facts: &Facts, file: &Loaded, doc: &Directive, list: &mut Vec<model::Command>) {
    let restart =
        facts.start_only.contains(&doc.name.as_str()) || facts.restart.contains(&doc.name.as_str());
    let merged = list.iter_mut().find(|c| c.name == doc.name);
    match merged {
        Some(command) => {
            command.contexts.insert(0, "server.cfg".into());
            command.summary = doc.summary.trim().to_owned();
            command.description = [doc.description.trim(), command.description.as_str()]
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join("\n\n");
            command.default = doc.default.clone().or_else(|| directive_default(&doc.name));
            command.example = Some(doc.example.clone());
            command.see = doc.see.clone();
            command.defined_in = file.path.clone();
        }
        None => list.push(model::Command {
            id: format!("ref:command/{}", doc.name),
            name: doc.name.clone(),
            aliases: Vec::new(),
            contexts: vec!["server.cfg".into()],
            group: None,
            summary: doc.summary.trim().to_owned(),
            description: doc.description.trim().to_owned(),
            usage: directive_usage(&doc.name, &doc.args),
            params: directive_params(&doc.args),
            options: Vec::new(),
            ace: None,
            status: doc.status.clone(),
            default: doc.default.clone().or_else(|| directive_default(&doc.name)),
            live: !restart && doc.status == "active" && doc.console.is_some(),
            console: doc.console.clone(),
            example: Some(doc.example.clone()),
            see: doc.see.clone(),
            defined_in: file.path.clone(),
        }),
    }
}

/// The defaults the code holds for server.cfg lines.
pub(super) fn directive_default(name: &str) -> Option<String> {
    match name {
        "sv_maxclients" => Some(romevi_session::MAX_PLAYERS.to_string()),
        "endpoint_add_tcp" => Some(romevi_session::DEFAULT_ADDRESS.to_owned()),
        _ => None,
    }
}
