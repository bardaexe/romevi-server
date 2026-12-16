// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's settings and permissions.

use super::*;
use crate::{
    docs::Loaded,
    facts::Facts,
    model::{self},
};
use romevi_server::reference::{self, Takes};

pub(super) fn settings(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> (Vec<model::Setting>, Vec<model::Convar>) {
    let mut list = Vec::new();
    let mut convars = Vec::new();
    let known =
        |name: &str| facts.settings.contains(name) || facts.world.iter().any(|(w, _)| *w == name);
    for file in files {
        for doc in &file.doc.setting {
            if !known(&doc.name) {
                problems.add(format!(
                    "{}: setting `{}` is described, but `set` does not treat it as the server's \
                     own",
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
            let line = format!("set {} \"{}\"", doc.name, doc.example);
            match (doc.status.as_str(), reference::check_config_line(&line)) {
                ("refused", Ok(())) => problems.add(format!(
                    "{}: `{}` is said to be refused, but server.cfg takes `{line}`",
                    file.path, doc.name
                )),
                ("refused", Err(_)) | (_, Ok(())) => {}
                (_, Err(why)) => problems.add(format!(
                    "{}: server.cfg refuses the example of `{}` (`{line}`): {why:#}",
                    file.path, doc.name
                )),
            }
            let world = facts.world.iter().find(|(w, _)| *w == doc.name);
            let (kind, takes, range, default, live, console) = match world {
                Some((name, takes)) => {
                    if doc.takes.is_some() || doc.default.is_some() {
                        problems.add(format!(
                            "{}: `{name}` takes and defaults come from the code; remove them",
                            file.path
                        ));
                    }
                    let (kind, text, range) = takes_text(*takes);
                    (
                        kind,
                        text,
                        range,
                        reference::world_setting_default(name),
                        true,
                        Some("set".to_owned()),
                    )
                }
                None => (
                    "text".to_owned(),
                    doc.takes.clone().unwrap_or_else(|| "text".into()),
                    None,
                    doc.default.clone(),
                    doc.status == "active"
                        && doc.console.is_some()
                        && !facts.restart.contains(&doc.name.as_str()),
                    doc.console.clone(),
                ),
            };
            if let Some((name, _)) = world {
                convars.push(model::Convar {
                    id: format!("ref:convar/{name}"),
                    name: (*name).to_owned(),
                    summary: doc.summary.trim().to_owned(),
                    kind: kind.clone(),
                    default: default.clone(),
                    setting: format!("ref:setting/{name}"),
                });
            }
            list.push(model::Setting {
                id: format!("ref:setting/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                kind,
                takes,
                range,
                default,
                live,
                console,
                convar: world.is_some(),
                status: doc.status.clone(),
                example: line,
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
    }
    let names = facts
        .settings
        .iter()
        .map(String::as_str)
        .chain(facts.world.iter().map(|(w, _)| *w));
    for name in names {
        if !list.iter().any(|s| s.name == name) {
            problems.add(format!(
                "`set {name}` is one of the server's own settings, which no [[setting]] \
                 describes: add it to crates/romevi-server/src/config.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    convars.sort_by(|a, b| a.id.cmp(&b.id));
    (list, convars)
}

pub(super) fn permissions(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> (Vec<model::Ace>, Vec<model::Principal>) {
    let allowed = |object: &str| {
        facts
            .default_aces
            .iter()
            .filter(|(_, o, allow)| o == object && *allow)
            .map(|(p, _, _)| p.clone())
            .collect::<Vec<_>>()
    };
    let mut aces = vec![model::Ace {
        id: "ref:ace/command".into(),
        object: "command".into(),
        summary: "Every command: covers `command.<name>` for each one, the server's and the \
                  resources'."
            .into(),
        allowed_by_default: allowed("command"),
        command: None,
    }];
    for command in &facts.commands {
        let object = format!("command.{}", command.name);
        aces.push(model::Ace {
            id: format!("ref:ace/{object}"),
            allowed_by_default: allowed(&object),
            object,
            summary: format!(
                "Run the console command `{}` from a resource's `Command.Run`{}.",
                command.name,
                if facts.player_commands.contains(&command.name) {
                    ", or as a player"
                } else {
                    ""
                }
            ),
            command: Some(format!("ref:command/{}", command.name)),
        });
    }
    for (principal, object, _) in &facts.default_aces {
        if !aces.iter().any(|a| &a.object == object) {
            problems.add(format!(
                "every server allows {principal} `{object}`, an object the reference does not list"
            ));
        }
    }
    aces.sort_by(|a, b| a.id.cmp(&b.id));
    let mut principals: Vec<model::Principal> = files
        .iter()
        .flat_map(|file| {
            file.doc.principal.iter().map(|doc| model::Principal {
                id: format!("ref:principal/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                defined_in: file.path.clone(),
            })
        })
        .collect();
    for known in [romevi_script::ace::ADMINS, romevi_script::ace::EVERYONE] {
        if !principals.iter().any(|p| p.name == known) {
            problems.add(format!("no [[principal]] describes `{known}`"));
        }
    }
    for principal in &principals {
        let written = principal.name.replace(['<', '>'], "x");
        if let Err(why) = romevi_script::ace::check_principal(&written) {
            problems.add(format!("principal `{}`: {why}", principal.name));
        }
    }
    principals.sort_by(|a, b| a.id.cmp(&b.id));
    (aces, principals)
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
