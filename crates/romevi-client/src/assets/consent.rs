// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's yes before the assets thread downloads a server's files while the game plays.
//!
//! Before the first byte of an index's files the thread asks the launcher (`assets-consent`, with
//! the sizes and what this game loaded on this server already, so that an answer never covers more
//! than the player agreed to). It answers "allow" or "refuse" from what the player allowed before the
//! join; the game asks nobody. Files refused wait for the player's next join. Until the launcher
//! answered, nothing is fetched and the game's state stays `downloading` at the bytes it has.
//!
//! An older launcher refuses the request, and a game may run without one: then `ROMEVI_ASSETS`
//! decides, as it did before (`never`: none). With a launcher that answers it does not count: it is of
//! the game's start, and the player may be on another server by now, with another answer.

use crate::platform::launcher::{self, Link, Request};
use serde::Deserialize;
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

/// The thread's naps between two asks of a launcher that did not answer.
const NAPS_PER_ASK: u32 = 20;
/// How a launcher refuses a request it does not know, the first released one included. Any other
/// refusal is no word on the files: nothing is downloaded for it.
const UNKNOWN_REQUEST: &str = "The launcher did not understand the game.";
/// What is to be downloaded: the bytes of every file the server streams now, the bytes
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
    /// An older launcher, which does not know the request.
    Older,
    /// Not answered this time: asked again.
    Unheard,
}

/// The launcher, as the thread asks it (tests answer themselves).
pub trait Launcher: Send {
    fn consent(&mut self, question: &Question) -> Heard;
}

/// The bytes of its files this server sent since the game came to it.
static LOADED: AtomicU64 = AtomicU64::new(0);

/// The game comes to a server: nothing is loaded yet.
pub fn begin() {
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

/// Whether the files of `question` may be downloaded: the launcher's answer, asked again while it
/// gives none; `nap` waits a little between looks. `before`: what holds with an older launcher.
/// None when `stop` ended the wait.
pub fn settle(
    launcher: &mut dyn Launcher,
    before: bool,
    question: &Question,
    stop: &AtomicBool,
    nap: &mut dyn FnMut(),
) -> Option<bool> {
    let mut naps = 0u32;
    while !stop.load(Ordering::Relaxed) {
        if naps.is_multiple_of(NAPS_PER_ASK) {
            match launcher.consent(question) {
                Heard::Allow => return Some(true),
                Heard::Older => return Some(before),
                Heard::Refuse => return Some(false),
                Heard::Unheard => {}
            }
        }
        nap();
        naps = naps.wrapping_add(1);
    }
    None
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
}

/// What an answer to `assets-consent` means.
fn heard(reply: Result<Value, launcher::Error>) -> Heard {
    match reply {
        Ok(value) => match serde_json::from_value::<Said>(value) {
            Ok(said) => match said.decision.as_str() {
                "allow" => Heard::Allow,
                // Nobody is asked while playing: a question is a no.
                "refuse" | "ask" => Heard::Refuse,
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
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;
