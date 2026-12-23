// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's settings and permissions.

use super::*;
use crate::{
    docs::{self, Loaded},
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
    for file in files {
        for doc in &file.doc.setting {
            let line = check_setting(facts, file, doc, problems);
            let world = facts.world.iter().find(|(w, _)| *w == doc.name);
            let value = setting_value(facts, file, doc, world, problems);
            if let Some((name, _)) = world {
                convars.push(model::Convar {
                    id: format!("ref:convar/{name}"),
                    name: (*name).to_owned(),
                    summary: doc.summary.trim().to_owned(),
                    kind: value.kind.clone(),
                    default: value.default.clone(),
                    setting: format!("ref:setting/{name}"),
                });
            }
            list.push(model::Setting {
                id: format!("ref:setting/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                kind: value.kind,
                takes: value.takes,
                range: value.range,
                default: value.default,
                live: value.live,
                console: value.console,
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

/// A `[[setting]]` against the code: `set` treats it as the server's own, its console command
/// exists, and server.cfg takes (or refuses, as it says) its example. The example's line.
fn check_setting(
    facts: &Facts,
    file: &Loaded,
    doc: &docs::Setting,
    problems: &mut Problems,
) -> String {
    let known =
        |name: &str| facts.settings.contains(name) || facts.world.iter().any(|(w, _)| *w == name);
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
    line
}

/// What a setting takes and holds, as the reference shows it.
struct SettingValue {
    kind: String,
    takes: String,
    range: Option<model::Range>,
    default: Option<String>,
    live: bool,
    console: Option<String>,
}

/// What a setting takes and holds: from the code for a world setting (`world`), else from its
/// `[[setting]]`.
fn setting_value(
    facts: &Facts,
    file: &Loaded,
    doc: &docs::Setting,
    world: Option<&(&'static str, Takes)>,
    problems: &mut Problems,
) -> SettingValue {
    match world {
        Some((name, takes)) => {
            if doc.takes.is_some() || doc.default.is_some() {
                problems.add(format!(
                    "{}: `{name}` takes and defaults come from the code; remove them",
                    file.path
                ));
            }
            let (kind, text, range) = takes_text(*takes);
            SettingValue {
                kind,
                takes: text,
                range,
                default: reference::world_setting_default(name),
                live: true,
                console: Some("set".to_owned()),
            }
        }
        None => SettingValue {
            kind: "text".to_owned(),
            takes: doc.takes.clone().unwrap_or_else(|| "text".into()),
            range: None,
            default: doc.default.clone(),
            live: doc.status == "active"
                && doc.console.is_some()
                && !facts.restart.contains(&doc.name.as_str()),
            console: doc.console.clone(),
        },
    }
}

pub(super) fn permissions(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> (Vec<model::Ace>, Vec<model::Principal>) {
    (aces(facts, problems), principals(files, problems))
}

/// The aces: every command's, and `command` for them all, with what each server allows.
fn aces(facts: &Facts, problems: &mut Problems) -> Vec<model::Ace> {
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
    aces
}

/// The principals the `[[principal]]` entries describe; the two every server has must be there.
fn principals(files: &[Loaded], problems: &mut Problems) -> Vec<model::Principal> {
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
    principals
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
        // Text as the editor reads its words: `off`, `log` or `refuse`.
        Takes::Choice(words) => ("text".into(), choices_text(words), None),
        Takes::Text => ("text".into(), "text".into(), None),
        Takes::List { most } => ("list".into(), format!("up to {most} words"), None),
        Takes::Points { most } => (
            "points".into(),
            format!("up to {most} places: x, y, z and an optional heading in degrees"),
            None,
        ),
    }
}

/// The words of a setting that takes one of a few: `` `off`, `log` or `refuse` ``.
fn choices_text(words: &[&str]) -> String {
    let quoted: Vec<String> = words.iter().map(|word| format!("`{word}`")).collect();
    match quoted.as_slice() {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => quoted.concat(),
    }
}
