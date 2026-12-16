// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console in a terminal: a prompt that stays at the bottom while the log prints above it,
//! a menu of completions on Tab (commands, players, resources, settings, a command's options),
//! a grey hint of what the command takes next (→ accepts the rest of a command's name), the
//! command word green when known and red when not, and the lines typed before (↑, Ctrl+R).
use super::complete::{Complete, param_index, typing};
use super::{Flow, Quit, builtin, command_names, execute, spec_of};
use crate::{app::Hub, log};
use nu_ansi_term::{Color as Ansi, Style};
use reedline::{
    DescriptionMode, Emacs, ExternalPrinter, FileBackedHistory, Hinter, History, IdeMenu, KeyCode,
    KeyModifiers, MenuBuilder, Prompt, PromptEditMode, PromptHistorySearch,
    PromptHistorySearchStatus, Reedline, ReedlineEvent, ReedlineMenu, Signal, StyledText,
    default_emacs_keybindings,
};
use std::{
    borrow::Cow,
    path::PathBuf,
    sync::{Weak, atomic::Ordering, mpsc::TrySendError},
    time::{Duration, Instant},
};

const MENU: &str = "completion_menu";

pub(super) fn run(shared: Weak<Hub>, history: Option<PathBuf>, quit: Quit) {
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

/// The grey text after the cursor: the rest of a command's name (→ takes it), then what the
/// command takes next.
pub(super) struct Hint {
    pub(super) shared: Weak<Hub>,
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
struct Highlight(Weak<Hub>);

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
struct ConsolePrompt(Weak<Hub>);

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
