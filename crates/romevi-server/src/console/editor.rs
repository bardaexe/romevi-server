// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console in a terminal: a prompt that stays at the bottom while the log prints above it,
//! a menu of completions on Tab (commands, players, resources, settings, a command's options),
//! a grey hint of what the command takes next (→ accepts the rest of a command's name), the
//! command word green when known and red when not, and the lines typed before (↑, Ctrl+R).
use super::{Flow, Quit, builtin, command_names, execute, spec_of};
use crate::{Shared, log};
use nu_ansi_term::{Color as Ansi, Style};
use reedline::{
    Completer, CompletionResult, DescriptionMode, Emacs, ExternalPrinter, FileBackedHistory,
    Hinter, History, IdeMenu, KeyCode, KeyModifiers, MenuBuilder, Prompt, PromptEditMode,
    PromptHistorySearch, PromptHistorySearchStatus, Reedline, ReedlineEvent, ReedlineMenu, Signal,
    Span, StyledText, Suggestion, default_emacs_keybindings,
};
use romevi_script::ParamKind;
use std::{
    borrow::Cow,
    path::PathBuf,
    sync::{Weak, atomic::Ordering, mpsc::TrySendError},
    time::{Duration, Instant},
};

const MENU: &str = "completion_menu";

pub(super) fn run(shared: Weak<Shared>, history: Option<PathBuf>, quit: Quit) {
    let printer = ExternalPrinter::<String>::new(4096);
    let lines = printer.sender();
    log::capture(move |line| {
        if let Err(TrySendError::Full(line) | TrySendError::Disconnected(line)) =
            lines.try_send(line)
        {
            // The printer is behind: write it straight out rather than lose it.
            eprintln!("{line}");
        }
    });
    let mut keys = default_emacs_keybindings();
    keys.add_binding(
        KeyModifiers::NONE,
        KeyCode::Tab,
        ReedlineEvent::UntilFound(vec![
            ReedlineEvent::Menu(MENU.into()),
            ReedlineEvent::MenuNext,
        ]),
    );
    keys.add_binding(
        KeyModifiers::SHIFT,
        KeyCode::BackTab,
        ReedlineEvent::MenuPrevious,
    );
    let menu = IdeMenu::default()
        .with_name(MENU)
        .with_default_border()
        .with_description_mode(DescriptionMode::PreferRight)
        .with_max_completion_height(12)
        .with_max_description_width(60)
        .with_text_style(Style::new().fg(Ansi::Fixed(252)))
        .with_selected_text_style(
            Style::new()
                .fg(Ansi::Fixed(255))
                .on(Ansi::Fixed(161))
                .bold(),
        )
        .with_description_text_style(Style::new().fg(Ansi::Fixed(245)))
        .with_match_text_style(Style::new().fg(Ansi::Fixed(213)).bold())
        .with_selected_match_text_style(
            Style::new()
                .fg(Ansi::Fixed(255))
                .on(Ansi::Fixed(161))
                .bold(),
        );
    let mut editor = Reedline::create()
        .with_completer(Box::new(Complete(shared.clone())))
        .with_hinter(Box::new(Hint {
            shared: shared.clone(),
            accept: String::new(),
        }))
        .with_highlighter(Box::new(Highlight(shared.clone())))
        .with_menu(ReedlineMenu::EngineCompleter(Box::new(menu)))
        .with_edit_mode(Box::new(Emacs::new(keys)))
        .with_quick_completions(false)
        .with_partial_completions(true)
        .with_external_printer(printer)
        .with_poll_interval(Duration::from_millis(50));
    if let Some(path) = history {
        match FileBackedHistory::with_file(1000, path) {
            Ok(history) => editor = editor.with_history(Box::new(history)),
            Err(error) => warn!("server", "the console keeps no history: {error}"),
        }
    }
    let prompt = ConsolePrompt(shared.clone());
    let mut interrupted: Option<Instant> = None;
    loop {
        let read = editor.read_line(&prompt);
        let Some(server) = shared.upgrade() else {
            break;
        };
        match read {
            Ok(Signal::Success(line)) => {
                interrupted = None;
                if let Flow::Quit = execute(&server, &line) {
                    drop(server);
                    log::release_sink();
                    quit("quit");
                    return;
                }
            }
            Ok(Signal::CtrlC(_)) => {
                if interrupted.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
                    drop(server);
                    log::release_sink();
                    quit("Ctrl+C");
                    return;
                }
                interrupted = Some(Instant::now());
                println!(
                    "{}",
                    paint_dim("Press Ctrl+C again (or type quit) to stop the server.")
                );
            }
            Ok(Signal::CtrlD) => {
                drop(server);
                log::release_sink();
                quit("Ctrl+D");
                return;
            }
            Ok(_) => {}
            Err(error) => {
                log::release_sink();
                error!(
                    "server",
                    "the console stopped: {error}; reading plain lines instead"
                );
                drop(server);
                super::plain(shared, quit);
                return;
            }
        }
    }
    log::release_sink();
}

fn paint_dim(text: &str) -> String {
    if log::color() {
        format!("\x1b[38;5;244m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// The words before the cursor, and the one being typed.
struct Typing<'a> {
    before: Vec<&'a str>,
    word: &'a str,
    start: usize,
}

fn typing(line: &str, pos: usize) -> Typing<'_> {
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
fn param_index(spec: &romevi_script::CommandSpec, words: &[&str]) -> Option<usize> {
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

pub(super) struct Complete(pub(super) Weak<Shared>);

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
    shared: &Shared,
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
        ("set", "variable", _) => {
            let mut list: Vec<_> = [
                ("sv_hostname", "the server's name"),
                ("sv_maxclients", "player slots"),
                ("voice_radius", "how far voices carry"),
            ]
            .iter()
            .map(|(k, help)| ((*k).to_owned(), None, Some((*help).to_owned())))
            .collect();
            list.extend(
                crate::config::WORLD_SETTINGS
                    .iter()
                    .map(|(k, _)| ((*k).to_owned(), None, Some("world setting".to_owned()))),
            );
            if let Ok(variables) = shared.convars.read() {
                list.extend(
                    variables
                        .keys()
                        .filter(|k| crate::config::WORLD_SETTINGS.iter().all(|(w, _)| w != k))
                        .map(|k| (k.clone(), None, Some("variable".to_owned()))),
                );
            }
            list
        }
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

/// The grey text after the cursor: the rest of a command's name (→ takes it), then what the
/// command takes next.
pub(super) struct Hint {
    pub(super) shared: Weak<Shared>,
    pub(super) accept: String,
}

impl Hinter for Hint {
    fn handle(
        &mut self,
        line: &str,
        pos: usize,
        _history: &dyn History,
        color: bool,
        _cwd: &str,
    ) -> String {
        self.accept.clear();
        let Some(shared) = self.shared.upgrade() else {
            return String::new();
        };
        if pos != line.len() || line.trim().is_empty() {
            return String::new();
        }
        let t = typing(line, pos);
        let (rest, usage) = if t.before.is_empty() {
            let word = t.word.trim_start_matches('/');
            let Some((name, _, _)) = command_names(&shared)
                .into_iter()
                .filter(|(name, _, _)| name.starts_with(word) && name.len() > word.len())
                .min_by_key(|(name, _, _)| name.len())
            else {
                return String::new();
            };
            self.accept = name[word.len()..].to_owned();
            let usage = spec_of(&shared, &name)
                .map(|(n, spec)| spec.usage(&n)[n.len()..].to_owned())
                .unwrap_or_default();
            (self.accept.clone(), usage)
        } else {
            let Some((name, spec)) = spec_of(&shared, t.before[0]) else {
                return String::new();
            };
            let args = &t.before[1..];
            let Some(mut index) = param_index(&spec, args) else {
                return String::new();
            };
            if !t.word.is_empty() {
                index += 1;
            }
            let left: Vec<_> = spec.params.iter().skip(index).collect();
            if left.is_empty() {
                return String::new();
            }
            let usage = romevi_script::CommandSpec {
                params: left.into_iter().cloned().collect(),
                ..Default::default()
            }
            .usage("");
            let _ = name;
            let lead = if t.word.is_empty() { "" } else { " " };
            (String::new(), format!("{lead}{}", usage.trim_start()))
        };
        if color {
            format!("\x1b[38;5;250m{rest}\x1b[38;5;240m{usage}\x1b[0m")
        } else {
            format!("{rest}{usage}")
        }
    }

    fn complete_hint(&self) -> String {
        self.accept.clone()
    }

    fn next_hint_token(&self) -> String {
        self.accept.clone()
    }
}

/// The command word green when the console knows it, red when not; options in cyan.
struct Highlight(Weak<Shared>);

impl reedline::Highlighter for Highlight {
    fn highlight(&self, line: &str, _cursor: usize) -> StyledText {
        let mut text = StyledText::new();
        let Some(shared) = self.0.upgrade() else {
            text.push((Style::new(), line.to_owned()));
            return text;
        };
        let trimmed = line.trim_start();
        let lead = &line[..line.len() - trimmed.len()];
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let (command, rest) = trimmed.split_at(end);
        text.push((Style::new(), lead.to_owned()));
        let name = command.trim_start_matches('/');
        let known = builtin(name).is_some()
            || shared
                .console
                .read()
                .is_ok_and(|c| c.commands.iter().any(|c| c.name == name));
        let style = if known {
            Style::new().fg(Ansi::Fixed(78)).bold()
        } else if rest.is_empty() {
            Style::new()
        } else {
            Style::new().fg(Ansi::Fixed(203))
        };
        text.push((style, command.to_owned()));
        let mut word = String::new();
        let flush = |word: &mut String, text: &mut StyledText| {
            if word.is_empty() {
                return;
            }
            let style = if word.starts_with("--") {
                Style::new().fg(Ansi::Fixed(117))
            } else {
                Style::new()
            };
            text.push((style, std::mem::take(word)));
        };
        for c in rest.chars() {
            if c.is_whitespace() {
                flush(&mut word, &mut text);
                text.push((Style::new(), c.to_string()));
            } else {
                word.push(c);
            }
        }
        flush(&mut word, &mut text);
        text
    }
}

/// `romevi ›` on the left; players and slots on the right.
struct ConsolePrompt(Weak<Shared>);

impl Prompt for ConsolePrompt {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        Cow::Borrowed("romevi")
    }

    fn render_prompt_right(&self) -> Cow<'_, str> {
        let Some(shared) = self.0.upgrade() else {
            return Cow::Borrowed("");
        };
        let players = shared
            .lobby
            .lock()
            .map(|l| l.seats.values().filter(|s| s.left.is_none()).count())
            .unwrap_or(0);
        Cow::Owned(format!(
            "{players}/{} players",
            shared.capacity.load(Ordering::Acquire)
        ))
    }

    fn render_prompt_indicator(&self, _mode: PromptEditMode) -> Cow<'_, str> {
        Cow::Borrowed(" › ")
    }

    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        Cow::Borrowed("… ")
    }

    fn render_prompt_history_search_indicator(&self, search: PromptHistorySearch) -> Cow<'_, str> {
        let failing = match search.status {
            PromptHistorySearchStatus::Passing => "",
            PromptHistorySearchStatus::Failing => "no match ",
        };
        Cow::Owned(format!("({failing}search: {}) ", search.term))
    }

    fn get_prompt_color(&self) -> Ansi {
        Ansi::Fixed(213)
    }

    fn get_indicator_color(&self) -> Ansi {
        Ansi::Fixed(244)
    }

    fn get_prompt_right_color(&self) -> Ansi {
        Ansi::Fixed(242)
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
