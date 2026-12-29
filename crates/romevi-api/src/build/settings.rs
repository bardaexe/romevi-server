// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys of server.toml (the settings and the reader's own) and the permissions.

use super::*;
use crate::{
    docs::{self, Loaded},
    facts::Facts,
    model::{self},
};
use romevi_server::{
    config::{
        CONFIG_FILE, FileKey, SECRETS_FILE, Setting, Shape, Takes, When,
        typed::{lines, string, written},
    },
    reference::check_config,
};

/// What a resource is allowed to pass players' lines on to the server's own commands
/// (`resources/host/operators.rs`).
const CONSOLE_CHAT: &str = "console.chat";

pub(super) fn settings(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> (Vec<model::Setting>, Vec<model::Convar>) {
    let mut list = Vec::new();
    let mut convars = Vec::new();
    for file in files {
        for doc in &file.doc.setting {
            let Some(setting) = facts.registry.setting(&doc.name) else {
                problems.add(format!(
                    "{}: setting `{}` is described, but the server has no such setting",
                    file.path, doc.name
                ));
                continue;
            };
            let entry = setting_entry(setting, doc, &file.path, problems);
            if setting.variable {
                convars.push(model::Convar {
                    id: format!("ref:convar/{}", doc.name),
                    name: doc.name.clone(),
                    summary: entry.summary.clone(),
                    kind: entry.kind.clone(),
                    default: setting.default.shown(),
                    setting: entry.id.clone(),
                });
            }
            list.push(entry);
        }
        for doc in &file.doc.key {
            let named = |key: &&FileKey| key.place.to_string() == doc.name;
            match facts.registry.keys.iter().find(named) {
                Some(key) => list.push(key_entry(key, doc, &file.path, problems)),
                None => problems.add(format!(
                    "{}: key `{}` is described, but server.toml has no such key",
                    file.path, doc.name
                )),
            }
        }
    }
    for place in facts.registry.places() {
        let described =
            |entry: &model::Setting| entry.table == place.table && entry.key == place.key;
        if !list.iter().any(described) {
            problems.add(format!(
                "server.toml has `{place}`, which no [[setting]] and no [[key]] describes: add it \
                 to crates/romevi-server/src/config.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    convars.sort_by(|a, b| a.id.cmp(&b.id));
    (list, convars)
}

/// A setting as the reference shows it, its example checked.
fn setting_entry(
    setting: &Setting,
    doc: &docs::Setting,
    path: &str,
    problems: &mut Problems,
) -> model::Setting {
    let example = lines(setting.place, &written(setting.takes, &doc.example));
    check_example(&doc.name, &example, setting.secret, path, problems);
    let default = setting.default.shown();
    let taken = takes_text(setting.takes);
    let live = setting.when == When::Live;
    model::Setting {
        id: format!("ref:setting/{}", doc.name),
        name: doc.name.clone(),
        table: setting.place.table.to_owned(),
        key: setting.place.key.to_owned(),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        kind: taken.kind.to_owned(),
        file_type: taken.file_type.to_owned(),
        takes: taken.words,
        range: taken.range,
        default: default.map(|default| written(setting.takes, &default)),
        live,
        secret: setting.secret,
        convar: setting.variable,
        example,
        console_example: live.then(|| format!("set {} {}", doc.name, doc.example)),
        see: doc.see.clone(),
        defined_in: path.to_owned(),
    }
}

/// A key of the reader's own as the reference shows it, its example checked.
fn key_entry(
    key: &FileKey,
    doc: &docs::FileKey,
    path: &str,
    problems: &mut Problems,
) -> model::Setting {
    let written = doc.example.trim();
    let example = if key.is_table() {
        written.to_owned()
    } else {
        lines(key.place, written)
    };
    check_example(&doc.name, &example, false, path, problems);
    let taken = shape_text(key.shape);
    let console = key.setting_name();
    let name = console.map_or_else(|| doc.name.clone(), str::to_owned);
    let default = key.default.shown().map(|text| match key.shape {
        Shape::Slots => text,
        Shape::Files | Shape::BlockedNames | Shape::Resources => "[]".to_owned(),
        _ => string(&text),
    });
    model::Setting {
        id: format!("ref:setting/{name}"),
        table: key.place.table.to_owned(),
        key: key.place.key.to_owned(),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        kind: taken.kind.to_owned(),
        file_type: taken.file_type.to_owned(),
        takes: taken.words,
        range: taken.range,
        default,
        live: key.when == When::Live,
        secret: false,
        convar: false,
        example,
        console_example: console.map(|command| format!("{command} {}", written.trim_matches('"'))),
        see: doc.see.clone(),
        defined_in: path.to_owned(),
        name,
    }
}

/// The example of `name` is one the server takes in the file it belongs in.
fn check_example(name: &str, example: &str, secret: bool, path: &str, problems: &mut Problems) {
    let file = if secret { SECRETS_FILE } else { CONFIG_FILE };
    if let Err(why) = check_config(file, example) {
        problems.add(format!(
            "{path}: the server refuses the example of `{name}`: {why}"
        ));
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
                  resources'. A player in the game needs `command.<name>` itself for those of \
                  the server's that change it."
            .into(),
        allowed_by_default: allowed("command"),
        command: None,
    }];
    aces.push(model::Ace {
        id: format!("ref:ace/{CONSOLE_CHAT}"),
        object: CONSOLE_CHAT.into(),
        summary: "Pass on what players write to the server's own commands, with \
                  `player:RunCommand`: for the one resource that is the chat. Each player still \
                  needs `command.<name>`, or the RCON password."
            .into(),
        allowed_by_default: allowed(CONSOLE_CHAT),
        command: None,
    });
    for command in &facts.commands {
        let object = format!("command.{}", command.name);
        aces.push(model::Ace {
            id: format!("ref:ace/{object}"),
            allowed_by_default: allowed(&object),
            object,
            summary: format!(
                "Run the console command `{}` from a resource's `Command.Run`{}.",
                command.name,
                if facts.admin_commands.contains(&command.name) {
                    ", or as a player"
                } else if facts.player_commands.contains(&command.name) {
                    ", or as a player, who needs this permission itself: `command` does not \
                     cover it in the game"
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

/// What a key takes, as the reference says it.
struct Taken {
    /// `number`, `whole`, `switch`, `text`, `list`, `points` or `table`.
    kind: &'static str,
    /// The TOML type.
    file_type: &'static str,
    words: String,
    range: Option<model::Range>,
}

impl Taken {
    fn new(kind: &'static str, file_type: &'static str, words: impl Into<String>) -> Self {
        Self {
            kind,
            file_type,
            words: words.into(),
            range: None,
        }
    }

    fn within(self, min: f64, max: f64, unit: &str) -> Self {
        let unit = (!unit.is_empty()).then(|| unit.trim().to_owned());
        Self {
            range: Some(model::Range { min, max, unit }),
            ..self
        }
    }
}

fn takes_text(takes: Takes) -> Taken {
    match takes {
        Takes::Number(min, max, unit) => {
            let words = format!("a number from {min} to {max}{unit}");
            Taken::new("number", "number", words).within(min, max, unit)
        }
        Takes::Whole(min, max, unit) => {
            let words = format!("a whole number from {min} to {max}{unit}");
            Taken::new("whole", "integer", words).within(min as f64, max as f64, unit)
        }
        Takes::Switch => Taken::new(
            "switch",
            "boolean",
            "`true` or `false` (on the console `on` or `off`)",
        ),
        Takes::Choice(words) => Taken::new("text", "string", choices_text(words)),
        Takes::Text => Taken::new("text", "string", "text in quotes"),
        Takes::List { most } => Taken::new(
            "list",
            "array",
            format!("a list of up to {most} words in quotes (on the console with spaces between)"),
        ),
        Takes::Points { most } => Taken::new(
            "points",
            "array",
            format!("a list of up to {most} places, `[x, y, z]` or `[x, y, z, heading]` each"),
        ),
    }
}

fn shape_text(shape: Shape) -> Taken {
    use romevi_server::config::keys::{MAX_BLOCKED_NAME, MAX_NAME};
    match shape {
        Shape::Files => Taken::new(
            "list",
            "array",
            "a list of `.toml` files, each a path in the server's folder",
        ),
        Shape::Name => Taken::new(
            "text",
            "string",
            format!("text of 1 to {MAX_NAME} characters on one line"),
        ),
        Shape::Slots => {
            let least = romevi_session::PLAYER_FLOOR;
            let most = romevi_session::PLAYER_CEILING;
            let words = format!("a whole number from {least} to {most}");
            Taken::new("whole", "integer", words).within(least as f64, most as f64, "")
        }
        Shape::Address => Taken::new("text", "string", "an address and a port, `\"ip:port\"`"),
        Shape::BlockedNames => Taken::new(
            "list",
            "array",
            format!("a list of words, each up to {MAX_BLOCKED_NAME} characters without spaces"),
        ),
        Shape::Resources => Taken::new(
            "list",
            "array",
            "a list of resources and `\"[category]\"` folders",
        ),
        Shape::Occluders => Taken::new("table", "table", "a table for each box, by its name"),
        Shape::EventZones => Taken::new("table", "table", "a table for each zone, by its name"),
        Shape::Permissions => Taken::new("table", "table", "a table for each principal"),
        Shape::Variables => Taken::new(
            "table",
            "table",
            "any keys with text, numbers, `true` or `false`, and tables of them",
        ),
    }
}

/// The words of a setting that takes one of a few: `` `"off"`, `"log"` or `"refuse"` ``.
fn choices_text(words: &[&str]) -> String {
    let quoted: Vec<String> = words.iter().map(|word| format!("`\"{word}\"`")).collect();
    match quoted.as_slice() {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => quoted.concat(),
    }
}
