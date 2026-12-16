// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console's completions on Tab: commands, then what the command's params can be (players,
//! resources, settings, principals, a command's options).
use super::{command_names, commands::setting_names, spec_of};
use crate::app::Hub;
use reedline::{Completer, CompletionResult, Span, Suggestion};
use romevi_script::ParamKind;
use std::sync::Weak;

/// The words before the cursor, and the one being typed.
pub(super) struct Typing<'a> {
    pub(super) before: Vec<&'a str>,
    pub(super) word: &'a str,
    pub(super) start: usize,
}

pub(super) fn typing(line: &str, pos: usize) -> Typing<'_> {
    let head = &line[..pos.min(line.len())];
    let start = head.rfind(char::is_whitespace).map_or(0, |i| i + 1);
    Typing {
        before: head[..start].split_whitespace().collect(),
        word: &head[start..],
        start,
    }
}

/// Which of a command's params the cursor is on, its options left out; None after an option
/// that takes a value (its value is free text).
pub(super) fn param_index(spec: &romevi_script::CommandSpec, words: &[&str]) -> Option<usize> {
    let mut index = 0;
    let mut skip = false;
    for word in words {
        if skip {
            skip = false;
            continue;
        }
        if let Some(name) = word.strip_prefix("--").filter(|_| !spec.options.is_empty()) {
            skip = spec
                .options
                .iter()
                .any(|o| o.name == name && o.value.is_some());
            continue;
        }
        index += 1;
    }
    (!skip).then_some(index)
}

fn matches(candidate: &str, word: &str) -> bool {
    candidate.to_lowercase().starts_with(&word.to_lowercase())
}

pub(super) struct Complete(pub(super) Weak<Hub>);

impl Completer for Complete {
    fn complete(&mut self, line: &str, pos: usize) -> CompletionResult {
        CompletionResult::fresh(self.suggestions(line, pos))
    }
}

impl Complete {
    fn suggestions(&self, line: &str, pos: usize) -> Vec<Suggestion> {
        let Some(shared) = self.0.upgrade() else {
            return Vec::new();
        };
        let typed = typing(line, pos);
        let span = Span::new(typed.start, pos);
        let Some(command) = typed.before.first() else {
            return command_suggestions(&shared, typed.word, span);
        };
        let Some((name, spec)) = spec_of(&shared, command) else {
            return Vec::new();
        };
        let args = &typed.before[1..];
        if typed.word.starts_with('-') {
            return unused_options(&spec, args, typed.word, span);
        }
        let Some(index) = param_index(&spec, args) else {
            return Vec::new();
        };
        let param = spec
            .params
            .get(index)
            .or_else(|| spec.params.last().filter(|p| p.kind == ParamKind::Text));
        let mut list = match param {
            Some(param) => values(&shared, &name, param, args)
                .into_iter()
                .filter(|(value, _, _)| matches(value, typed.word))
                .map(|(value, display, description)| suggestion(span, value, display, description))
                .collect(),
            None => Vec::new(),
        };
        if typed.word.is_empty() {
            list.extend(unused_options(&spec, args, typed.word, span));
        }
        list
    }
}

/// One suggestion over `span`, followed by a space when taken.
fn suggestion(
    span: Span,
    value: String,
    display: Option<String>,
    description: Option<String>,
) -> Suggestion {
    Suggestion {
        value,
        display_override: display,
        description,
        span,
        append_whitespace: true,
        ..Default::default()
    }
}

/// The commands whose name starts with `word`, by name.
fn command_suggestions(shared: &Hub, word: &str, span: Span) -> Vec<Suggestion> {
    let word = word.trim_start_matches('/');
    let mut list: Vec<Suggestion> = command_names(shared)
        .into_iter()
        .filter(|(name, _, _)| matches(name, word))
        .map(|(name, help, _)| suggestion(span, name, None, help))
        .collect();
    list.sort_by(|a, b| a.value.cmp(&b.value));
    list
}

/// The options of `spec` not given in `args` yet that start with `word`.
fn unused_options(
    spec: &romevi_script::CommandSpec,
    args: &[&str],
    word: &str,
    span: Span,
) -> Vec<Suggestion> {
    spec.options
        .iter()
        .filter(|option| {
            !args.iter().any(|arg| {
                arg.trim_start_matches("--").split('=').next() == Some(option.name.as_str())
            })
        })
        .filter(|option| matches(&format!("--{}", option.name), word))
        .map(|option| {
            suggestion(
                span,
                format!("--{}", option.name),
                option
                    .value
                    .as_ref()
                    .map(|value| format!("--{} <{value}>", option.name)),
                option.help.clone(),
            )
        })
        .collect()
}

/// One value a param can be: (value, how the menu shows it, a description).
type Choice = (String, Option<String>, Option<String>);

/// What a param can be: (value, how the menu shows it, a description).
fn values(
    shared: &Hub,
    command: &str,
    param: &romevi_script::CommandParam,
    args: &[&str],
) -> Vec<Choice> {
    if !param.choices.is_empty() {
        return listed_choices(command, &param.choices);
    }
    match (command, param.name.as_str(), param.kind) {
        ("help", _, _) => command_names(shared)
            .into_iter()
            .map(|(name, help, _)| (name, None, help))
            .collect(),
        ("verbosity", "topic", _) => crate::log::TOPICS
            .iter()
            .map(|(topic, help)| ((*topic).to_owned(), None, Some((*help).to_owned())))
            .collect(),
        ("set", "variable", _) => setting_names(shared),
        ("unset", _, _) => convar_names(shared),
        (_, _, ParamKind::Player) => players(shared),
        (_, _, ParamKind::Resource) => resources(shared, command),
        (_, _, ParamKind::Boolean) => ["true", "false"]
            .iter()
            .map(|word| ((*word).to_owned(), None, None))
            .collect(),
        ("admin", "account", _) if args.first() == Some(&"remove") => admin_accounts(shared),
        ("add_principal" | "remove_principal", "parent", _)
        | ("add_ace" | "remove_ace" | "test_ace", "principal", _) => principals(shared),
        _ => Vec::new(),
    }
}

/// A param's own choices; `verbosity`'s levels say what each adds.
fn listed_choices(command: &str, choices: &[String]) -> Vec<Choice> {
    let help = |choice: &str| match (command, choice) {
        ("verbosity", level) => {
            crate::log::Level::parse(level).map(|level| level.describe().to_owned())
        }
        _ => None,
    };
    choices
        .iter()
        .map(|choice| (choice.clone(), None, help(choice)))
        .collect()
}

/// The convars set now.
fn convar_names(shared: &Hub) -> Vec<Choice> {
    shared
        .convars
        .read()
        .map(|convars| {
            convars
                .keys()
                .map(|key| (key.clone(), None, None))
                .collect()
        })
        .unwrap_or_default()
}

/// The players on the server: their id, shown with their name and whether they are an admin.
fn players(shared: &Hub) -> Vec<Choice> {
    let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
    lobby
        .seats
        .iter()
        .filter(|(_, seat)| seat.left.is_none())
        .map(|(id, seat)| {
            let name = lobby.players.get(id).map_or("?", |p| p.name.as_str());
            let admin = if shared.is_admin(*id, seat) {
                " · admin"
            } else {
                ""
            };
            (
                id.get().to_string(),
                Some(format!("{} {name}", id.get())),
                Some(format!("{name}{admin}")),
            )
        })
        .collect()
}

/// The resources `command` can act on, with their state; for the commands that take one, the
/// categories too.
fn resources(shared: &Hub, command: &str) -> Vec<Choice> {
    let (catalog, categories) = shared
        .console
        .read()
        .map(|console| (console.resources.clone(), console.categories.clone()))
        .unwrap_or_default();
    let mut list: Vec<_> = catalog
        .iter()
        .filter(|resource| match command {
            "stop" | "restart" => resource.state == super::State::Running,
            "start" => resource.state != super::State::Running,
            _ => true,
        })
        .map(|resource| {
            let state = match &resource.state {
                super::State::Running => "running".to_owned(),
                super::State::Stopped => "stopped".to_owned(),
                super::State::Failed(why) => format!("failed: {why}"),
            };
            (resource.name.clone(), None, Some(state))
        })
        .collect();
    if matches!(command, "start" | "stop" | "restart" | "ensure") {
        list.extend(categories.into_iter().map(|category| {
            let inside = catalog
                .iter()
                .filter(|resource| {
                    resource
                        .category
                        .as_deref()
                        .is_some_and(|path| path.split('/').any(|part| part == category))
                })
                .count();
            (
                category,
                None,
                Some(format!(
                    "category · {inside} resource{}",
                    if inside == 1 { "" } else { "s" }
                )),
            )
        }));
    }
    list
}

/// The portal accounts that are admins (`admin remove`).
fn admin_accounts(shared: &Hub) -> Vec<Choice> {
    shared
        .permissions
        .read()
        .map(|permissions| {
            permissions
                .links()
                .filter(|(_, parent)| *parent == romevi_script::ace::ADMINS)
                .filter_map(|(child, _)| child.strip_prefix("identifier.account:"))
                .map(|account| (account.to_owned(), None, None))
                .collect()
        })
        .unwrap_or_default()
}

/// The principals the permissions name, and the two built in.
fn principals(shared: &Hub) -> Vec<Choice> {
    let mut known: std::collections::BTreeSet<String> = [
        romevi_script::ace::ADMINS.to_owned(),
        romevi_script::ace::EVERYONE.to_owned(),
    ]
    .into();
    if let Ok(permissions) = shared.permissions.read() {
        known.extend(permissions.aces().map(|ace| ace.principal.clone()));
        known.extend(permissions.links().map(|(_, parent)| parent.clone()));
    }
    known.into_iter().map(|name| (name, None, None)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_typed_word_and_the_param_it_fills() {
        let t = typing("kick 3 bad", 10);
        assert_eq!((t.before, t.word, t.start), (vec!["kick", "3"], "bad", 7));
        let t = typing("kick ", 5);
        assert_eq!((t.before, t.word), (vec!["kick"], ""));
        let spec = romevi_script::CommandSpec {
            options: vec![romevi_script::CommandOption {
                name: "reason".into(),
                help: None,
                value: Some("text".into()),
            }],
            ..Default::default()
        };
        assert_eq!(param_index(&spec, &["3"]), Some(1));
        assert_eq!(
            param_index(&spec, &["--reason"]),
            None,
            "an option's value is free text"
        );
        assert_eq!(param_index(&spec, &["--reason", "x", "4"]), Some(1));
    }
}
