// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console in a terminal: a prompt that stays at the bottom while the log prints above it,
//! a menu of completions on Tab (commands, players, resources, settings, a command's options),
//! a grey hint of what the command takes next (→ accepts the rest of a command's name), the
//! command word green when known and red when not, and the lines typed before (↑, Ctrl+R).
use super::complete::{Complete, Typing, param_index, typing};
use super::paint::{DIM, paint};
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

/// Log lines the printer holds before a line is written straight out instead.
const PRINTER_CAPACITY: usize = 4096;
/// The most completions the menu shows at once.
const MENU_HEIGHT: u16 = 12;
/// The widest a completion's description is drawn, in characters.
const MENU_DESCRIPTION_WIDTH: u16 = 60;
/// How often the editor looks for log lines to print above the prompt.
const POLL_EVERY: Duration = Duration::from_millis(50);
/// The lines of history kept in the history file.
const HISTORY_LINES: usize = 1000;
/// A second Ctrl+C within this stops the server.
const CONFIRM_QUIT_WITHIN: Duration = Duration::from_secs(3);

/// Colours of the terminal's 256-colour palette.
mod colour {
    /// A completion's text.
    pub(super) const TEXT: u8 = 252;
    /// The text of the selected completion.
    pub(super) const SELECTED: u8 = 255;
    /// Behind the selected completion.
    pub(super) const SELECTED_BACKGROUND: u8 = 161;
    /// A completion's description.
    pub(super) const DESCRIPTION: u8 = 245;
    /// The part of a completion that matches what was typed; also the prompt.
    pub(super) const MATCH: u8 = 213;
    /// The prompt's `›` (notes are `paint::DIM`, the same colour).
    pub(super) const DIM: u8 = 244;
    /// The rest of a command's name in the hint.
    pub(super) const HINT_NAME: u8 = 250;
    /// What the command takes, in the hint.
    pub(super) const HINT_USAGE: u8 = 240;
    /// A command the console knows.
    pub(super) const KNOWN: u8 = 78;
    /// A command the console does not know.
    pub(super) const UNKNOWN: u8 = 203;
    /// A command's `--option`.
    pub(super) const OPTION: u8 = 117;
    /// The players and slots right of the prompt.
    pub(super) const PROMPT_RIGHT: u8 = 242;
}

pub(super) fn run(shared: Weak<Hub>, history: Option<PathBuf>, quit: Quit) {
    let printer = ExternalPrinter::<String>::new(PRINTER_CAPACITY);
    capture_log(&printer);
    let mut editor = Reedline::create()
        .with_completer(Box::new(Complete(shared.clone())))
        .with_hinter(Box::new(Hint {
            shared: shared.clone(),
            accept: String::new(),
        }))
        .with_highlighter(Box::new(Highlight(shared.clone())))
        .with_menu(ReedlineMenu::EngineCompleter(Box::new(menu())))
        .with_edit_mode(Box::new(Emacs::new(keybindings())))
        .with_quick_completions(false)
        .with_partial_completions(true)
        .with_external_printer(printer)
        .with_poll_interval(POLL_EVERY);
    if let Some(path) = history {
        match FileBackedHistory::with_file(HISTORY_LINES, path) {
            Ok(history) => editor = editor.with_history(Box::new(history)),
            Err(error) => warn!("server", "the console keeps no history: {error}"),
        }
    }
    read_lines(&mut editor, shared, &quit);
}

/// The log prints above the prompt from now on.
fn capture_log(printer: &ExternalPrinter<String>) {
    let lines = printer.sender();
    log::capture(move |line| {
        if let Err(TrySendError::Full(line) | TrySendError::Disconnected(line)) =
            lines.try_send(line)
        {
            // The printer is behind: write it straight out rather than lose it.
            eprintln!("{line}");
        }
    });
}

/// Emacs keys, with Tab and Shift+Tab going through the completions.
fn keybindings() -> reedline::Keybindings {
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
    keys
}

/// The menu of completions, descriptions on the right.
fn menu() -> IdeMenu {
    let selected = Style::new()
        .fg(Ansi::Fixed(colour::SELECTED))
        .on(Ansi::Fixed(colour::SELECTED_BACKGROUND))
        .bold();
    IdeMenu::default()
        .with_name(MENU)
        .with_default_border()
        .with_description_mode(DescriptionMode::PreferRight)
        .with_max_completion_height(MENU_HEIGHT)
        .with_max_description_width(MENU_DESCRIPTION_WIDTH)
        .with_text_style(Style::new().fg(Ansi::Fixed(colour::TEXT)))
        .with_selected_text_style(selected)
        .with_description_text_style(Style::new().fg(Ansi::Fixed(colour::DESCRIPTION)))
        .with_match_text_style(Style::new().fg(Ansi::Fixed(colour::MATCH)).bold())
        .with_selected_match_text_style(selected)
}

/// Reads and runs lines until the console is told to quit or the server is gone.
fn read_lines(editor: &mut Reedline, shared: Weak<Hub>, quit: &Quit) {
    let prompt = ConsolePrompt(shared.clone());
    let mut interrupted: Option<Instant> = None;
    loop {
        let read = editor.read_line(&prompt);
        let Some(server) = shared.upgrade() else {
            break;
        };
        let stop = match read {
            Ok(Signal::Success(line)) => {
                interrupted = None;
                matches!(execute(&server, &line), Flow::Quit).then_some("quit")
            }
            Ok(Signal::CtrlC(_)) => {
                if interrupted.is_some_and(|at| at.elapsed() < CONFIRM_QUIT_WITHIN) {
                    Some("Ctrl+C")
                } else {
                    interrupted = Some(Instant::now());
                    println!(
                        "{}",
                        paint(DIM, "Press Ctrl+C again (or type quit) to stop the server.")
                    );
                    None
                }
            }
            Ok(Signal::CtrlD) => Some("Ctrl+D"),
            Ok(_) => None,
            Err(error) => {
                log::release_sink();
                error!(
                    "server",
                    "the console stopped: {error}; reading plain lines instead"
                );
                drop(server);
                super::plain(shared, quit.clone());
                return;
            }
        };
        if let Some(why) = stop {
            drop(server);
            log::release_sink();
            quit(why);
            return;
        }
    }
    log::release_sink();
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
        let typed = typing(line, pos);
        let (rest, usage) = if typed.before.is_empty() {
            let Some(hint) = name_hint(&shared, typed.word) else {
                return String::new();
            };
            self.accept = hint.0.clone();
            hint
        } else {
            let Some(usage) = params_hint(&shared, &typed) else {
                return String::new();
            };
            (String::new(), usage)
        };
        if color {
            format!(
                "\x1b[38;5;{}m{rest}\x1b[38;5;{}m{usage}\x1b[0m",
                colour::HINT_NAME,
                colour::HINT_USAGE
            )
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

/// The rest of the shortest command name that starts with `word`, and what it takes.
fn name_hint(shared: &Hub, word: &str) -> Option<(String, String)> {
    let word = word.trim_start_matches('/');
    let (name, _, _) = command_names(shared)
        .into_iter()
        .filter(|(name, _, _)| name.starts_with(word) && name.len() > word.len())
        .min_by_key(|(name, _, _)| name.len())?;
    let usage = spec_of(shared, &name)
        .map(|(found, spec)| spec.usage(&found)[found.len()..].to_owned())
        .unwrap_or_default();
    Some((name[word.len()..].to_owned(), usage))
}

/// The params a command still takes after what was typed.
fn params_hint(shared: &Hub, typed: &Typing<'_>) -> Option<String> {
    let (_, spec) = spec_of(shared, typed.before[0])?;
    let mut index = param_index(&spec, &typed.before[1..])?;
    if !typed.word.is_empty() {
        index += 1;
    }
    let left: Vec<_> = spec.params.iter().skip(index).cloned().collect();
    if left.is_empty() {
        return None;
    }
    let usage = romevi_script::CommandSpec {
        params: left,
        ..Default::default()
    }
    .usage("");
    let lead = if typed.word.is_empty() { "" } else { " " };
    Some(format!("{lead}{}", usage.trim_start()))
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
                .is_ok_and(|catalog| catalog.commands.iter().any(|command| command.name == name));
        let style = if known {
            Style::new().fg(Ansi::Fixed(colour::KNOWN)).bold()
        } else if rest.is_empty() {
            Style::new()
        } else {
            Style::new().fg(Ansi::Fixed(colour::UNKNOWN))
        };
        text.push((style, command.to_owned()));
        let mut word = String::new();
        let flush = |word: &mut String, text: &mut StyledText| {
            if word.is_empty() {
                return;
            }
            let style = if word.starts_with("--") {
                Style::new().fg(Ansi::Fixed(colour::OPTION))
            } else {
                Style::new()
            };
            text.push((style, std::mem::take(word)));
        };
        for character in rest.chars() {
            if character.is_whitespace() {
                flush(&mut word, &mut text);
                text.push((Style::new(), character.to_string()));
            } else {
                word.push(character);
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
            .map(|lobby| {
                lobby
                    .seats
                    .values()
                    .filter(|seat| seat.left.is_none())
                    .count()
            })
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
        Ansi::Fixed(colour::MATCH)
    }

    fn get_indicator_color(&self) -> Ansi {
        Ansi::Fixed(colour::DIM)
    }

    fn get_prompt_right_color(&self) -> Ansi {
        Ansi::Fixed(colour::PROMPT_RIGHT)
    }
}
