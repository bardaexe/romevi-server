// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference put together, the script surface checked against it, and the server's
//! commands and the server.cfg directives.

use super::*;
use crate::{
    docs::{self, Example, Loaded, Param},
    facts::Facts,
    model::{self, Api},
};
use romevi_script::CommandSpec;
use romevi_server::reference::{self as server, Takes};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn assemble(
    facts: &Facts,
    files: &[Loaded],
    example_files: &[docs::LoadedExamples],
    mut natives: model::Natives,
) -> anyhow::Result<Api> {
    let mut problems = Problems::default();
    let crate::classes::Built {
        mut classes,
        shapes,
        reasons,
        mut globals,
        mut page,
    } = crate::classes::assemble(&facts.records, files, &mut problems);
    surface(facts, &globals, &mut problems);
    let events = events(facts, files, &mut problems);
    let commands = commands(facts, files, &mut problems);
    let (settings, convars) = settings(facts, files, &mut problems);
    let manifest = manifest(facts, files, &mut problems);
    let (aces, principals) = permissions(facts, files, &mut problems);

    // Examples kept apart from the entries, by id; one still to be written is not shown. Every
    // id must be an entry's; what an example says is checked in `example_check/`.
    let mut by_id: BTreeMap<String, Vec<Example>> = BTreeMap::new();
    let mut known: BTreeMap<String, &str> = BTreeMap::new();
    for file in example_files {
        for (id, example) in &file.examples {
            known.entry(id.clone()).or_insert(&file.path);
            if !example.todo {
                by_id.entry(id.clone()).or_default().push(example.clone());
            }
        }
    }
    let mut take = |id: &str, into: &mut Vec<Example>| {
        known.remove(id);
        if let Some(more) = by_id.remove(id) {
            into.extend(more);
        }
    };
    for class in &mut classes {
        take(&class.id, &mut class.examples);
        for member in class.functions.iter_mut().chain(&mut class.methods) {
            take(&member.id, &mut member.examples);
        }
        for property in &mut class.properties {
            take(&property.id, &mut property.examples);
        }
        for hook in &mut class.hooks {
            take(&hook.id, &mut hook.examples);
        }
    }
    for global in &mut globals {
        take(&global.id, &mut global.examples);
    }
    for member in &mut page {
        take(&member.id, &mut member.examples);
    }
    for native in &mut natives.entries {
        take(&native.id, &mut native.examples);
    }
    for (id, file) in known {
        if id.starts_with("ref:native/") {
            problems.add(format!(
                "{file}: examples for `{id}`: no native has that name"
            ));
        } else {
            problems.add(format!(
                "{file}: `{id}` is not the id of a class, a member, a Lua global, a page member \
                 or a native"
            ));
        }
    }

    // Every `see` names an id that exists.
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for class in &classes {
        ids.insert(&class.id);
        ids.extend(class.functions.iter().map(|x| x.id.as_str()));
        ids.extend(class.methods.iter().map(|x| x.id.as_str()));
        ids.extend(class.properties.iter().map(|x| x.id.as_str()));
        ids.extend(class.hooks.iter().map(|x| x.id.as_str()));
    }
    ids.extend(shapes.iter().map(|x| x.id.as_str()));
    ids.extend(reasons.iter().map(|x| x.id.as_str()));
    ids.extend(globals.iter().map(|x| x.id.as_str()));
    ids.extend(page.iter().map(|x| x.id.as_str()));
    ids.extend(events.iter().map(|x| x.id.as_str()));
    ids.extend(commands.iter().map(|x| x.id.as_str()));
    ids.extend(settings.iter().map(|x| x.id.as_str()));
    ids.extend(convars.iter().map(|x| x.id.as_str()));
    ids.extend(manifest.iter().map(|x| x.id.as_str()));
    ids.extend(aces.iter().map(|x| x.id.as_str()));
    ids.extend(principals.iter().map(|x| x.id.as_str()));
    ids.extend(natives.entries.iter().map(|x| x.id.as_str()));
    let mut sees: Vec<(&String, &Vec<String>)> = events
        .iter()
        .map(|x| (&x.id, &x.see))
        .chain(commands.iter().map(|x| (&x.id, &x.see)))
        .chain(settings.iter().map(|x| (&x.id, &x.see)))
        .chain(manifest.iter().map(|x| (&x.id, &x.see)))
        .chain(shapes.iter().map(|x| (&x.id, &x.see)))
        .chain(globals.iter().map(|x| (&x.id, &x.see)))
        .chain(page.iter().map(|x| (&x.id, &x.see)))
        .collect();
    for class in &classes {
        sees.push((&class.id, &class.see));
        for member in class
            .functions
            .iter()
            .chain(&class.methods)
            .chain(&class.call)
        {
            sees.push((&member.id, &member.see));
        }
        sees.extend(class.properties.iter().map(|x| (&x.id, &x.see)));
        sees.extend(class.hooks.iter().map(|x| (&x.id, &x.see)));
    }
    for (id, see) in sees {
        for target in see {
            if !ids.contains(target.as_str()) {
                problems.add(format!("`{id}` refers to `{target}`, which is no id"));
            }
        }
    }
    if !problems.0.is_empty() {
        anyhow::bail!(
            "the API reference and the code disagree ({} problems):\n- {}",
            problems.0.len(),
            problems.0.join("\n- ")
        );
    }
    let members = classes
        .iter()
        .map(|c| c.functions.len() + c.methods.len() + c.properties.len() + c.hooks.len())
        .sum();
    let counts = BTreeMap::from([
        ("classes", classes.len()),
        ("members", members),
        ("shapes", shapes.len()),
        ("reasons", reasons.len()),
        ("globals", globals.len()),
        ("page", page.len()),
        ("events", events.len()),
        ("commands", commands.len()),
        ("settings", settings.len()),
        ("convars", convars.len()),
        ("manifest", manifest.len()),
        ("aces", aces.len()),
        ("principals", principals.len()),
        ("natives", natives.entries.len()),
    ]);
    Ok(Api {
        schema_version: model::SCHEMA_VERSION,
        generated_by: "cargo run -p romevi-api",
        protocol: server::PROTOCOL.to_owned(),
        game_build: facts.game_build.clone(),
        id_kinds: id_kinds(),
        counts,
        classes,
        shapes,
        reasons,
        globals,
        page,
        events,
        commands,
        settings,
        convars,
        manifest,
        aces,
        principals,
        natives,
    })
}

/// Rule 1 of the reference, for the globals: on each side, scripts have the classes and groups
/// the runtime recorded (checked against `[[class]]` in `classes.rs`), the `[[global]]` names,
/// and Lua's own that the sandbox keeps. Any other global is a problem.
pub(super) fn surface(facts: &Facts, globals: &[model::Global], problems: &mut Problems) {
    for side in SIDES {
        let (surface, baseline) = facts.side(side);
        let recorded: BTreeSet<&str> = facts
            .records
            .get(side)
            .into_iter()
            .flatten()
            .map(|record| record.name.as_str())
            .collect();
        for global in surface {
            let root = global.name.split(['.', ':']).next().unwrap_or_default();
            let described = globals
                .iter()
                .any(|g| g.name == global.name && g.sides.iter().any(|s| s == side));
            if internal(&global.name)
                || recorded.contains(root)
                || described
                || baseline.iter().any(|b| b.name == global.name)
            {
                continue;
            }
            problems.add(format!(
                "{side} scripts have `{}` ({}), which is not part of the API: scripts have only \
                 its classes and groups, the [[global]] names and Lua's own",
                global.name, global.kind
            ));
        }
        for global in globals.iter().filter(|g| g.sides.iter().any(|s| s == side)) {
            if !surface.iter().any(|g| g.name == global.name) {
                problems.add(format!(
                    "{}: [[global]] `{}` is described for {side}, but {side} scripts do not \
                     have it",
                    global.defined_in, global.name
                ));
            }
        }
    }
    for global in globals {
        if global.sides.is_empty() || global.sides.iter().any(|s| !SIDES.contains(&s.as_str())) {
            problems.add(format!(
                "{}: [[global]] `{}` has sides {:?}; they are server and ingame",
                global.defined_in, global.name, global.sides
            ));
        }
    }
}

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

fn commands(facts: &Facts, files: &[Loaded], problems: &mut Problems) -> Vec<model::Command> {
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
    let mut list: Vec<model::Command> = facts
        .commands
        .iter()
        .map(|c| {
            let mut contexts = vec!["console".to_owned()];
            if c.name != "quit" {
                contexts.push("resource".to_owned());
            }
            if facts.player_commands.contains(&c.name) {
                contexts.push("player".to_owned());
            }
            let (description, defined_in) = notes
                .get(c.name)
                .map_or(("", c.defined_in.as_str()), |(d, p)| (*d, *p));
            model::Command {
                id: format!("ref:command/{}", c.name),
                name: c.name.to_owned(),
                aliases: c.aliases.iter().map(|a| (*a).to_owned()).collect(),
                contexts,
                group: Some(c.group.to_owned()),
                summary: c.spec.help.clone().unwrap_or_default(),
                description: description.trim().to_owned(),
                usage: c.spec.usage(c.name),
                params: command_params(&c.spec),
                options: c
                    .spec
                    .options
                    .iter()
                    .map(|o| model::CommandOption {
                        name: o.name.clone(),
                        value: o.value.clone(),
                        doc: o.help.clone().unwrap_or_default(),
                    })
                    .collect(),
                ace: Some(format!("command.{}", c.name)),
                status: "active".into(),
                default: None,
                live: true,
                console: None,
                example: None,
                see: Vec::new(),
                defined_in: defined_in.to_owned(),
            }
        })
        .collect();
    let mut documented = BTreeSet::new();
    for file in files {
        for doc in &file.doc.directive {
            documented.insert(doc.name.clone());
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
                let checked = server::check_config_line(&doc.example);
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
            let restart = facts.start_only.contains(&doc.name.as_str())
                || facts.restart.contains(&doc.name.as_str());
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

/// The defaults the code holds for server.cfg lines.
pub(super) fn directive_default(name: &str) -> Option<String> {
    match name {
        "sv_maxclients" => Some(romevi_session::MAX_PLAYERS.to_string()),
        "endpoint_add_tcp" => Some(romevi_session::DEFAULT_ADDRESS.to_owned()),
        _ => None,
    }
}

pub(super) fn takes_text(takes: Takes) -> (String, String, Option<model::Range>) {
    match takes {
        Takes::Number(min, max, unit) => (
            "number".into(),
            format!("a number from {min} to {max}{unit}"),
            Some(model::Range {
                min,
                max,
                unit: (!unit.is_empty()).then(|| unit.trim().to_owned()),
            }),
        ),
        Takes::Whole(min, max, unit) => (
            "whole".into(),
            format!("a whole number from {min} to {max}{unit}"),
            Some(model::Range {
                min: min as f64,
                max: max as f64,
                unit: (!unit.is_empty()).then(|| unit.trim().to_owned()),
            }),
        ),
        Takes::Switch => (
            "switch".into(),
            "on or off (also 1/0, true/false, yes/no)".into(),
            None,
        ),
        Takes::Text => ("text".into(), "text".into(), None),
    }
}
