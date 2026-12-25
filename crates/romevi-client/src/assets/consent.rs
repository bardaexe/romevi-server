// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's yes before the assets thread downloads a server's files while the game plays.
//!
//! Before the first byte of an index's files the thread asks the launcher (`assets-consent`, with
//! the sizes and what this game loaded on this server already, so that an answer never covers more
//! than the player agreed to): it answers from the player's choice and their answers for the server
//! ("allow" or "refuse"), or "ask". Then the framework's own page asks the player
//! (`crate::pages::assets_consent`, shown from [`open`]) while the launcher's window shows the
//! same question; the first answer, from either, settles both: one given here goes to the
//! launcher (`assets-answer`), one given there comes back at the next ask. Until then nothing is
//! fetched and the game's state stays `downloading` at the bytes it has.
//!
//! An older launcher refuses the request, and a game may run without one: then `ROMEVI_ASSETS`
//! decides, as it did before (`never`: none). With a launcher that answers it does not count: it is of
//! the game's start, and the player may be on another server by now, with another answer.

use crate::platform::launcher::{self, Link, Request};
use serde::Deserialize;
use serde_json::Value;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

/// Random bytes of a prompt's id: the page's answer names it, and no server can guess it.
const PROMPT_ID_BYTES: usize = 16;
/// The thread's naps between two asks of the launcher: an answer in the window reaches the game
/// within this many naps.
const NAPS_PER_ASK: u32 = 20;
/// How a launcher refuses a request it does not know, the first released one included. Any other
/// refusal is no word on the files: nothing is downloaded for it.
const UNKNOWN_REQUEST: &str = "The launcher did not understand the game.";
/// The longest server name shown.
const MAX_NAME: usize = 100;

/// What the player is asked about: the bytes of every file the server streams now, the bytes
/// this game lacks, and in how many files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question {
    pub total: u64,
    pub missing: u64,
    pub files: usize,
    /// The bytes this game loaded already since it came to this server.
    pub loaded: u64,
}

/// What the launcher said to `assets-consent`.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Allow,
    Refuse,
    /// The player is asked: the server's name as the launcher knows it, and the page's words.
    Ask {
        name: String,
        text: Value,
    },
    /// An older launcher, which does not know the request.
    Older,
    /// Not answered this time: asked again.
    Unheard,
}

/// The player's answer on the page.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// Download, this time.
    Once,
    /// Download, and the launcher keeps it for the server until its files grow.
    Remember,
    /// Nothing is downloaded: the game shows its own things.
    NotNow,
}

/// The launcher, as the thread asks it (tests answer themselves).
pub trait Launcher: Send {
    fn consent(&mut self, question: &Question) -> Heard;
    fn answer(&mut self, allow: bool, remember: bool, total: u64);
}

/// The question the page shows now.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub id: String,
    pub name: String,
    pub question: Question,
    pub text: Value,
}

#[derive(Default)]
struct Asking {
    open: Option<Prompt>,
    answered: Option<Choice>,
}

static ASKING: Mutex<Option<Asking>> = Mutex::new(None);
/// The bytes of its files this server sent since the game came to it.
static LOADED: AtomicU64 = AtomicU64::new(0);

/// The game comes to a server: nothing is asked and nothing loaded yet.
pub fn begin() {
    close();
    LOADED.store(0, Ordering::Relaxed);
}

/// The server sent `bytes` more.
pub fn loaded(bytes: u64) {
    LOADED.fetch_add(bytes, Ordering::Relaxed);
}

/// What [`loaded`] counted.
pub fn loaded_here() -> u64 {
    LOADED.load(Ordering::Relaxed)
}

fn with<T>(work: impl FnOnce(&mut Asking) -> T) -> T {
    let mut asking = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    work(asking.get_or_insert_with(Asking::default))
}

/// The question the page shows now, if any.
pub fn open() -> Option<Prompt> {
    with(|asking| asking.open.clone())
}

/// The page's answer to prompt `id`: whether that prompt is the one open.
pub fn answered(id: &str, choice: Choice) -> bool {
    with(|asking| {
        let open = asking.open.as_ref().is_some_and(|prompt| prompt.id == id);
        if open {
            asking.answered = Some(choice);
        }
        open
    })
}

/// A fresh prompt id: random bytes as hex. None when the system gives no random bytes.
fn prompt_id() -> Option<String> {
    let mut bytes = [0u8; PROMPT_ID_BYTES];
    getrandom::fill(&mut bytes).ok()?;
    Some(hex::encode(bytes))
}

/// Opens the page's question about `question`, unless it is open already.
fn ask_player(question: &Question, name: &str, text: Value) {
    with(|asking| {
        if asking
            .open
            .as_ref()
            .is_some_and(|prompt| prompt.question == *question)
        {
            return;
        }
        let Some(id) = prompt_id() else { return };
        tracing::info!(
            "assets: the player is asked about {} file(s), {} bytes",
            question.files,
            question.missing
        );
        asking.answered = None;
        asking.open = Some(Prompt {
            id,
            name: name
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_NAME)
                .collect(),
            question: *question,
            text,
        });
    });
}

fn close() {
    with(|asking| {
        asking.open = None;
        asking.answered = None;
    });
}

/// Whether the files of `question` may be downloaded: asks the launcher, and the player while
/// it says "ask"; `nap` waits a little between looks. `before`: what holds with an older launcher.
/// None when `stop` ended the wait.
pub fn settle(
    launcher: &mut dyn Launcher,
    before: bool,
    question: &Question,
    stop: &AtomicBool,
    nap: &mut dyn FnMut(),
) -> Option<bool> {
    let mut naps = 0u32;
    let settled = loop {
        if stop.load(Ordering::Relaxed) {
            break None;
        }
        if naps.is_multiple_of(NAPS_PER_ASK) {
            match launcher.consent(question) {
                Heard::Allow => break Some(true),
                Heard::Older => break Some(before),
                Heard::Refuse => break Some(false),
                Heard::Ask { name, text } => ask_player(question, &name, text),
                Heard::Unheard => {}
            }
        }
        if let Some(choice) = with(|asking| asking.answered.take()) {
            let allow = choice != Choice::NotNow;
            launcher.answer(allow, choice == Choice::Remember, question.total);
            break Some(allow);
        }
        nap();
        naps = naps.wrapping_add(1);
    };
    close();
    settled
}

/// The launcher on the game's pipe.
pub struct Pipe {
    link: Link,
    counter: Arc<AtomicU64>,
}

impl Pipe {
    /// This game's launcher, whether it started the game or the game asked for it; none without one.
    pub fn of_game() -> Option<Self> {
        Some(Self {
            link: Link::of_game().ok()?,
            counter: launcher::counter(),
        })
    }

    /// What the assets thread asks: the launcher, when there is one.
    pub fn asker() -> Option<Box<dyn Launcher>> {
        Some(Box::new(Self::of_game()?))
    }

    fn request(&self, request: &Request) -> Result<Value, launcher::Error> {
        let n = self.counter.fetch_add(1, Ordering::AcqRel) + 1;
        self.link.request(n, request)
    }
}

/// The launcher's answer to `assets-consent`.
#[derive(Deserialize)]
struct Said {
    decision: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    text: Value,
}

/// What an answer to `assets-consent` means.
fn heard(reply: Result<Value, launcher::Error>) -> Heard {
    match reply {
        Ok(value) => match serde_json::from_value::<Said>(value) {
            Ok(said) => match said.decision.as_str() {
                "allow" => Heard::Allow,
                "refuse" => Heard::Refuse,
                "ask" => Heard::Ask {
                    name: said.name,
                    text: said.text,
                },
                _ => Heard::Unheard,
            },
            Err(_) => Heard::Unheard,
        },
        Err(launcher::Error::Refused(words)) if words == UNKNOWN_REQUEST => Heard::Older,
        Err(_) => Heard::Unheard,
    }
}

impl Launcher for Pipe {
    fn consent(&mut self, question: &Question) -> Heard {
        heard(self.request(&Request::AssetsConsent {
            total: question.total,
            missing: question.missing,
            files: question.files,
            loaded: question.loaded,
        }))
    }

    fn answer(&mut self, allow: bool, remember: bool, total: u64) {
        let told = self.request(&Request::AssetsAnswer {
            allow,
            remember,
            total,
        });
        if let Err(error) = told {
            tracing::warn!("assets: the launcher did not hear the player's answer ({error})");
        }
    }
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;
