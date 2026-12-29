// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game that another launcher started says to ROME VI's launcher to get a link of its own
//! (romevi-client `docs/ROMEVI-MOD.md`): one line on the pipe of the Windows user, and one line back.
//! What is here is the words, and when to ask and to start a launcher; the pipe and the program are
//! `crate::selfhost`'s.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use romevi_abi::runtimes::Setting;
use serde::{Deserialize, Serialize};

/// The form of the line, and what it asks for.
const VERSION: u32 = 1;
const ATTACH: &str = "attach";
/// How soon a launcher that was started is asked again, and for how long.
const ASK_AGAIN: Duration = Duration::from_millis(500);
const STARTS_WITHIN: Duration = Duration::from_secs(60);
/// How often a launcher is looked for after that: the player may open one later.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// The secret of the link the game got, for the game that a title starting itself again becomes.
pub const KEPT_LINK: &str = "ROMEVI_KEPT_LINK";
/// The variables ROME VI sets itself in the game: not a part of how the game was started.
pub const OWN_VARIABLES: [&str; 3] = ["ROMEVI_CLIENT_DLL", "ROMEVI_HOME", KEPT_LINK];

/// The game's line.
#[derive(Debug, Serialize)]
pub struct Line {
    op: &'static str,
    v: u32,
    #[serde(flatten)]
    pub game: Game,
}

/// What the line says of the game.
#[derive(Debug, Serialize)]
pub struct Game {
    /// The version of ROME VI in it.
    pub version: String,
    pub runtime: Runtime,
    pub switches: Switches,
    pub mods_folders: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    /// What else of the player's data goes with them into a server's: their settings in the game and the
    /// answers they gave its first pages, never their story. A folder goes with all that is in it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub carry: Vec<Settings>,
    pub start: Start,
    /// The secret of the link it has already ([`KEPT_LINK`]).
    pub link: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Runtime {
    pub name: String,
    pub known: bool,
}

/// The names of the runtime's variables, for a start into a server.
#[derive(Debug, Default, Serialize)]
pub struct Switches {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mods_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_folder: Option<String>,
    /// What takes the runtime's own Discord presence away: on a server the launcher shows the player's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence_off: Option<Setting>,
}

/// The runtime's settings file, or another file or folder of the player's data, and its place in a data
/// folder, with `/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub file: PathBuf,
    pub place: String,
}

/// How the game was started. An environment may hold anything: it is never logged.
#[derive(Clone, Default, Serialize)]
pub struct Start {
    pub command_line: String,
    pub folder: PathBuf,
    pub environment: BTreeMap<String, String>,
}

impl std::fmt::Debug for Start {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Start").finish_non_exhaustive()
    }
}

impl Start {
    /// This start without the variable `off`, the runtime's switch that turns its mods off: a start by the
    /// launcher needs the runtime to load ROME VI, also when another loader brought it into this game.
    #[must_use]
    pub fn without(mut self, off: &str) -> Self {
        (self.environment).retain(|name, _| !name.eq_ignore_ascii_case(off));
        self
    }

    /// The start as `variables` have it, without what ROME VI set itself. Windows' own hidden
    /// variables (their names begin with `=`) are left out.
    pub fn new(
        command_line: String,
        folder: PathBuf,
        variables: impl Iterator<Item = (String, String)>,
    ) -> Self {
        let own = |name: &str| {
            OWN_VARIABLES
                .iter()
                .any(|own| own.eq_ignore_ascii_case(name))
        };
        Self {
            command_line,
            folder,
            environment: variables
                .filter(|(name, _)| !name.is_empty() && !name.starts_with('=') && !own(name))
                .collect(),
        }
    }
}

impl Line {
    pub fn of(game: Game) -> Self {
        Self {
            op: ATTACH,
            v: VERSION,
            game,
        }
    }
}

/// The two values of the game's link.
#[derive(Clone, Deserialize, PartialEq, Eq)]
pub struct Given {
    pub pipe: String,
    pub secret: String,
}

impl std::fmt::Debug for Given {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Given")
            .field("pipe", &self.pipe)
            .finish_non_exhaustive()
    }
}

/// What asking came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Link(Given),
    /// A launcher answered that it cannot be, in words for the player.
    Refused(String),
    /// No launcher is there.
    Nobody,
}

#[derive(Deserialize)]
struct Reply {
    ok: bool,
    value: Option<Given>,
    error: Option<String>,
}

/// The launcher's line back.
pub fn read(line: &str) -> Answer {
    const NOT_UNDERSTOOD: &str = "the launcher's answer was not understood";
    match serde_json::from_str(line) {
        Ok(Reply {
            ok: true,
            value: Some(link),
            ..
        }) => Answer::Link(link),
        Ok(Reply {
            ok: false,
            error: Some(words),
            ..
        }) => Answer::Refused(words),
        _ => Answer::Refused(NOT_UNDERSTOOD.to_owned()),
    }
}

/// What to do after a launcher was asked.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Start a launcher, then ask again after this long.
    Start(Duration),
    Wait(Duration),
}

/// When a launcher is asked. One is started by itself once at the most: a player who ends it wants it
/// ended, until they press the overlay's key.
#[derive(Debug)]
pub struct Asking {
    started: Option<Instant>,
    /// One is started without the player's asking.
    by_itself: bool,
}

impl Asking {
    /// `first`: this game had no launcher yet; else the one it had was closed.
    pub fn new(first: bool) -> Self {
        Self {
            started: None,
            by_itself: first,
        }
    }

    /// The player pressed the overlay's key at `now`, and nobody answered.
    pub fn wanted(&mut self, now: Instant) -> Next {
        match self.started {
            Some(at) if now.saturating_duration_since(at) < STARTS_WITHIN => Next::Wait(ASK_AGAIN),
            _ => {
                self.started = Some(now);
                Next::Start(ASK_AGAIN)
            }
        }
    }

    /// Nobody answered at `now`.
    pub fn nobody(&mut self, now: Instant) -> Next {
        match self.started {
            None if self.by_itself => self.wanted(now),
            None => Next::Wait(LOOK_AGAIN),
            Some(at) if now.saturating_duration_since(at) < STARTS_WITHIN => Next::Wait(ASK_AGAIN),
            Some(_) => Next::Wait(LOOK_AGAIN),
        }
    }

    /// A launcher refused: it may not later, when another game has ended.
    pub fn refused(&self) -> Next {
        Next::Wait(LOOK_AGAIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn start() -> Start {
        let variables = [
            ("PATH", "C:/"),
            ("=C:", "C:/game"),
            ("ROMEVI_MOD_HOME", "D:/mod"),
            ("romevi_home", "ours"),
            ("ROMEVI_CLIENT_DLL", "ours"),
            (KEPT_LINK, "ours"),
        ];
        let variables = variables.map(|(name, value)| (name.to_owned(), value.to_owned()));
        Start::new(
            "runtime.exe run".into(),
            "C:/game".into(),
            variables.into_iter(),
        )
    }

    #[test]
    fn a_start_leaves_out_the_switch_that_turns_mods_off() {
        let start = start().without("path");
        assert_eq!(start.command_line, "runtime.exe run");
        let kept: Vec<_> = start.environment.into_keys().collect();
        assert_eq!(kept, ["ROMEVI_MOD_HOME"]);
    }

    #[test]
    fn the_line_says_what_the_launcher_reads() {
        let line = Line::of(Game {
            version: "0.2.0".into(),
            runtime: Runtime {
                name: "Stand-in 1.0".into(),
                known: true,
            },
            switches: Switches {
                mods_folder: Some("MODS".into()),
                presence_off: Some(Setting {
                    name: "PRESENCE".into(),
                    value: "0".into(),
                }),
                ..Switches::default()
            },
            mods_folders: vec!["C:/game/mods".into()],
            settings: None,
            carry: Vec::new(),
            start: start(),
            link: None,
        });
        assert!(!format!("{line:?}").contains("PATH"), "never logged");
        assert_eq!(
            serde_json::to_value(line).unwrap(),
            json!({"op": "attach", "v": 1, "version": "0.2.0",
                "runtime": {"name": "Stand-in 1.0", "known": true},
                "switches": {"mods_folder": "MODS",
                    "presence_off": {"name": "PRESENCE", "value": "0"}},
                "mods_folders": ["C:/game/mods"],
                "start": {"command_line": "runtime.exe run", "folder": "C:/game",
                    "environment": {"PATH": "C:/", "ROMEVI_MOD_HOME": "D:/mod"}},
                "link": null})
        );
    }

    #[test]
    fn an_answer_is_a_link_or_words() {
        let link = read(r#"{"ok":true,"value":{"pipe":"p","secret":"hush"}}"#);
        let given = Given {
            pipe: "p".into(),
            secret: "hush".into(),
        };
        assert!(!format!("{given:?}").contains("hush"), "never logged");
        assert_eq!(link, Answer::Link(given));
        let refused = read(r#"{"ok":false,"error":"Another game runs."}"#);
        assert_eq!(refused, Answer::Refused("Another game runs.".into()));
        for line in ["", "{}", r#"{"ok":true}"#, r#"{"ok":false}"#] {
            assert!(matches!(read(line), Answer::Refused(_)), "{line}");
        }
    }

    #[test]
    fn a_launcher_is_started_once_and_looked_for_ever_after() {
        let start = Instant::now();
        let mut asking = Asking::new(true);
        assert_eq!(asking.nobody(start), Next::Start(ASK_AGAIN));
        let soon = start + STARTS_WITHIN / 2;
        assert_eq!(asking.nobody(soon), Next::Wait(ASK_AGAIN));
        let late = start + STARTS_WITHIN;
        assert_eq!(asking.nobody(late), Next::Wait(LOOK_AGAIN));
        assert_eq!(asking.refused(), Next::Wait(LOOK_AGAIN));
        // The player's key starts one again, once for all its presses.
        assert_eq!(asking.wanted(late), Next::Start(ASK_AGAIN));
        assert_eq!(
            asking.wanted(late + STARTS_WITHIN / 2),
            Next::Wait(ASK_AGAIN)
        );
    }

    #[test]
    fn a_launcher_the_player_closed_is_started_only_by_their_key() {
        let now = Instant::now();
        let mut asking = Asking::new(false);
        assert_eq!(asking.nobody(now), Next::Wait(LOOK_AGAIN));
        assert_eq!(asking.wanted(now), Next::Start(ASK_AGAIN));
        assert_eq!(asking.nobody(now), Next::Wait(ASK_AGAIN));
    }
}
