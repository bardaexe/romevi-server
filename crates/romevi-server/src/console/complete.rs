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
        let t = typing(line, pos);
        let span = Span::new(t.start, pos);
        let suggest =
            |value: String, display: Option<String>, description: Option<String>| Suggestion {
                value,
                display_override: display,
                description,
                span,
                append_whitespace: true,
                ..Default::default()
            };
        // The command itself.
        let Some(command) = t.before.first() else {
            let word = t.word.trim_start_matches('/');
            let mut list: Vec<Suggestion> = command_names(&shared)
                .into_iter()
                .filter(|(name, _, _)| matches(name, word))
                .map(|(name, help, _)| suggest(name, None, help))
                .collect();
            list.sort_by(|a, b| a.value.cmp(&b.value));
            return list;
        };
        let Some((name, spec)) = spec_of(&shared, command) else {
            return Vec::new();
        };
        let args = &t.before[1..];
        let unused_options = || {
            spec.options
                .iter()
                .filter(|o| {
                    !args.iter().any(|w| {
                        w.trim_start_matches("--").split('=').next() == Some(o.name.as_str())
                    })
                })
                .filter(|o| matches(&format!("--{}", o.name), t.word))
                .map(|o| {
                    suggest(
                        format!("--{}", o.name),
                        o.value.as_ref().map(|v| format!("--{} <{v}>", o.name)),
                        o.help.clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        if t.word.starts_with('-') {
            return unused_options();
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
                .filter(|(value, _, _)| matches(value, t.word))
                .map(|(value, display, description)| suggest(value, display, description))
                .collect(),
            None => Vec::new(),
        };
        if t.word.is_empty() {
            list.extend(unused_options());
        }
        list
    }
}

/// What a param can be: (value, how the menu shows it, a description).
fn values(
    shared: &Hub,
    command: &str,
    param: &romevi_script::CommandParam,
    args: &[&str],
) -> Vec<(String, Option<String>, Option<String>)> {
    if !param.choices.is_empty() {
        let help = |choice: &str| match (command, choice) {
            ("verbosity", level) => {
                crate::log::Level::parse(level).map(|l| l.describe().to_owned())
            }
            _ => None,
        };
        return param
            .choices
            .iter()
            .map(|c| (c.clone(), None, help(c)))
            .collect();
    }
    match (command, param.name.as_str(), param.kind) {
        ("help", _, _) => command_names(shared)
            .into_iter()
            .map(|(name, help, _)| (name, None, help))
            .collect(),
        ("verbosity", "topic", _) => crate::log::TOPICS
            .iter()
            .map(|(t, help)| ((*t).to_owned(), None, Some((*help).to_owned())))
            .collect(),
        ("set", "variable", _) => setting_names(shared),
        ("unset", _, _) => shared
            .convars
            .read()
            .map(|v| v.keys().map(|k| (k.clone(), None, None)).collect())
            .unwrap_or_default(),
        (_, _, ParamKind::Player) => {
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
        (_, _, ParamKind::Resource) => {
            let (catalog, categories) = shared
                .console
                .read()
                .map(|c| (c.resources.clone(), c.categories.clone()))
                .unwrap_or_default();
            let mut list: Vec<_> = catalog
                .iter()
                .filter(|r| match command {
                    "stop" | "restart" => r.state == super::State::Running,
                    "start" => r.state != super::State::Running,
                    _ => true,
                })
                .map(|r| {
                    let state = match &r.state {
                        super::State::Running => "running".to_owned(),
                        super::State::Stopped => "stopped".to_owned(),
                        super::State::Failed(why) => format!("failed: {why}"),
                    };
                    (r.name.clone(), None, Some(state))
                })
                .collect();
            if matches!(command, "start" | "stop" | "restart" | "ensure") {
                list.extend(categories.into_iter().map(|category| {
                    let inside = catalog
                        .iter()
                        .filter(|r| {
                            r.category
                                .as_deref()
                                .is_some_and(|c| c.split('/').any(|part| part == category))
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
        (_, _, ParamKind::Boolean) => ["true", "false"]
            .iter()
            .map(|b| ((*b).to_owned(), None, None))
            .collect(),
        ("admin", "account", _) if args.first() == Some(&"remove") => shared
            .permissions
            .read()
            .map(|p| {
                p.links()
                    .filter(|(_, parent)| *parent == romevi_script::ace::ADMINS)
                    .filter_map(|(child, _)| child.strip_prefix("identifier.account:"))
                    .map(|account| (account.to_owned(), None, None))
                    .collect()
            })
            .unwrap_or_default(),
        ("add_principal" | "remove_principal", "parent", _)
        | ("add_ace" | "remove_ace" | "test_ace", "principal", _) => {
            let mut known: std::collections::BTreeSet<String> = [
                romevi_script::ace::ADMINS.to_owned(),
                romevi_script::ace::EVERYONE.to_owned(),
            ]
            .into();
            if let Ok(p) = shared.permissions.read() {
                known.extend(p.aces().map(|a| a.principal.clone()));
                known.extend(p.links().map(|(_, parent)| parent.clone()));
            }
            known.into_iter().map(|k| (k, None, None)).collect()
        }
        _ => Vec::new(),
    }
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
