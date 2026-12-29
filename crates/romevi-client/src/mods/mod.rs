// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The programs among a server's mods, in the game. The launcher asked the player and fetched
//! them; here each is checked again, unpacked into a folder of its own and loaded before the game
//! begins, only in a game that was started for that server. A loaded program stays until the game
//! ends, so every way off such a server is a restart, and a join needs exactly the loaded ones.
//! Mods that are only files come as streamed assets and are none of this module's.

#[cfg(windows)]
mod load;
#[cfg(any(windows, test))]
mod package;
#[cfg(any(windows, test))]
mod trying;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;

use crate::platform::launcher::{Error, Link, Request};

/// Why the game cannot switch or leave in place, as the launcher is told.
pub(crate) const WHY: &str = "server-mods";
/// The folder of this under the user's local application data, the launcher's and the game's.
#[cfg(windows)]
const FOLDER: [&str; 2] = ["ROME VI", "server-mods"];

/// One program as the launcher names it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Program {
    id: String,
    name: String,
    version: String,
    sha256: String,
    /// The files of it that are loaded; empty: chosen here.
    #[serde(default)]
    entry: Vec<String>,
}

/// The launcher's answer about one of them.
#[derive(Debug, Deserialize)]
struct Answer {
    /// The server they are for, as the launcher started this game for it.
    server: String,
    r#mod: Option<Program>,
}

/// What came of loading at the game's start.
#[derive(Debug)]
struct Loaded {
    /// The hashes of the programs in the game.
    hashes: Vec<String>,
    /// Every file of theirs, where ROME VI put it: a module of the game from one of these is no
    /// other mod.
    files: Vec<PathBuf>,
    /// Why some of them are not in the game, though the server has them.
    failed: Option<String>,
}

static LOADED: Mutex<Loaded> = Mutex::new(Loaded {
    hashes: Vec::new(),
    files: Vec::new(),
    failed: None,
});

fn loaded() -> std::sync::MutexGuard<'static, Loaded> {
    LOADED.lock().unwrap_or_else(|e| e.into_inner())
}

/// `%LOCALAPPDATA%\ROME VI\server-mods`.
#[cfg(windows)]
fn folder() -> Option<PathBuf> {
    let base = crate::platform::settings::path("LOCALAPPDATA").filter(|path| path.is_absolute())?;
    Some(FOLDER.iter().fold(base, |path, part| path.join(part)))
}

/// Every program the launcher names for `server`. None from a launcher that does not know the
/// question.
fn asked(
    server: &str,
    mut ask: impl FnMut(u64) -> Result<serde_json::Value, Error>,
) -> Result<Vec<Program>, String> {
    let mut programs = Vec::new();
    loop {
        let answer = match ask(programs.len() as u64) {
            Ok(answer) => answer,
            Err(Error::Refused(_)) if programs.is_empty() => return Ok(programs),
            Err(error) => return Err(error.to_string()),
        };
        let answer: Answer = serde_json::from_value(answer)
            .map_err(|_| "the launcher's answer about the mods cannot be read".to_owned())?;
        let Some(program) = answer.r#mod else {
            return Ok(programs);
        };
        if answer.server != server {
            return Err("the launcher named the mods of another server".into());
        }
        if !romevi_mods::is_sha256(&program.sha256) {
            return Err("the launcher named a mod without its hash".into());
        }
        programs.push(program);
        if programs.len() > romevi_mods::listing::MAX_PROGRAMS {
            return Err("the launcher named more programs than a server may have".into());
        }
    }
}

fn ask_launcher(link: &Link, counter: &AtomicU64) -> Result<Vec<Program>, String> {
    let server = crate::platform::target::server().unwrap_or_default();
    asked(&server, |at| {
        let number = counter.fetch_add(1, Ordering::AcqRel) + 1;
        link.request(number, &Request::Mods { at })
    })
}

/// At the start of a game for a server, before the game begins: its programs are checked and
/// loaded. What fails is said when the game joins; the game never joins with some of them.
#[cfg(windows)]
pub(crate) fn load_at_start() {
    let Ok(link) = Link::of_game() else {
        return;
    };
    let programs = match ask_launcher(&link, &crate::platform::launcher::counter()) {
        Ok(programs) if programs.is_empty() => return,
        Ok(programs) => programs,
        Err(why) => {
            tracing::error!("server mods: none is loaded: {why}");
            loaded().failed = Some(why);
            return;
        }
    };
    let folder = folder().ok_or_else(|| "this Windows user has no folder for them".to_owned());
    let outcome = folder.and_then(|folder| load::all(&folder, &programs));
    match outcome {
        Ok(files) => {
            let mut loaded = loaded();
            loaded.hashes = programs.into_iter().map(|one| one.sha256).collect();
            loaded.files = files;
        }
        Err(why) => {
            tracing::error!("server mods: {why}");
            loaded().failed = Some(why);
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn load_at_start() {}

/// Whether a program of a server's was loaded, or tried: the game keeps it until it ends.
pub(crate) fn any() -> bool {
    let loaded = loaded();
    !loaded.hashes.is_empty() || loaded.failed.is_some()
}

/// The hashes of the loaded programs, in the server's order.
pub(crate) fn hashes() -> Vec<String> {
    loaded().hashes.clone()
}

/// The files of the loaded programs, each by its full path.
pub(crate) fn files() -> Vec<PathBuf> {
    loaded().files.clone()
}

/// Whether the game may join the server it is to join now: with exactly the programs that are in
/// it. An error is for the player.
pub(crate) fn check_join(link: &Link, counter: &AtomicU64) -> Result<(), String> {
    let wanted = ask_launcher(link, counter)?;
    may_join(&wanted, &loaded())
}

fn may_join(wanted: &[Program], loaded: &Loaded) -> Result<(), String> {
    if let Some(why) = &loaded.failed {
        return Err(format!("This server's mods could not be loaded: {why}"));
    }
    let same = wanted.len() == loaded.hashes.len()
        && wanted.iter().all(|one| loaded.hashes.contains(&one.sha256));
    if same {
        Ok(())
    } else {
        Err("The game has to be started again for this server's mods. Join again.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn program(id: &str) -> Program {
        Program {
            id: id.into(),
            name: id.into(),
            version: "1".into(),
            sha256: romevi_mods::sha256(id.as_bytes()),
            entry: Vec::new(),
        }
    }

    fn answers(server: &str, ids: &[&str]) -> impl FnMut(u64) -> Result<serde_json::Value, Error> {
        let (server, ids) = (server.to_owned(), ids.len());
        move |at| {
            let one = program(&at.to_string());
            let named = json!({"id": one.id, "name": one.name, "version": one.version,
                "sha256": one.sha256, "entry": []});
            let named = if (at as usize) < ids {
                named
            } else {
                json!(null)
            };
            Ok(json!({"server": server, "mark": "m", "count": ids, "mod": named}))
        }
    }

    #[test]
    fn the_programs_are_those_of_this_server_only() {
        assert_eq!(asked("a:1", answers("a:1", &["x", "y"])).unwrap().len(), 2);
        assert!(asked("a:1", answers("a:1", &[])).unwrap().is_empty());
        assert!(asked("a:1", answers("b:1", &["x"])).is_err());
        assert!(asked("a:1", answers("a:1", &["x"; 9])).is_err());
        // An older launcher does not know the question; a silent one is no answer.
        assert!(
            asked("a:1", |_| Err(Error::Refused("?".into())))
                .unwrap()
                .is_empty()
        );
        assert!(asked("a:1", |_| Err(Error::Protocol)).is_err());
        let no_hash = json!({"server": "a:1", "mod": {"id": "x", "name": "x", "version": "1", "sha256": "../x"}});
        assert!(asked("a:1", |_| Ok(no_hash.clone())).is_err());
    }

    #[test]
    fn a_join_needs_exactly_the_loaded_programs() {
        let mut loaded = Loaded {
            hashes: vec![program("a").sha256, program("b").sha256],
            files: Vec::new(),
            failed: None,
        };
        assert!(may_join(&[program("b"), program("a")], &loaded).is_ok());
        assert!(may_join(&[program("a")], &loaded).is_err());
        assert!(
            may_join(&[], &loaded).is_err(),
            "another server, or single player"
        );
        assert!(may_join(&[program("a"), program("c")], &loaded).is_err());
        loaded.failed = Some("why".into());
        assert!(may_join(&[program("a"), program("b")], &loaded).is_err());
        loaded.failed = None;
        loaded.hashes.clear();
        assert!(may_join(&[], &loaded).is_ok());
        assert!(may_join(&[program("a")], &loaded).is_err());
    }
}
