// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the framework is loaded by: ROME VI's own game client, whose launcher chose a server before
//! the game started, or another runtime, as a mod. As a mod it hosts itself (`crate::selfhost`) and
//! changes nothing of the game's until the player joins a server.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use romevi_abi::runtimes::{Description, Runtime, own_client};

use super::settings;

static OTHER_RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// The framework hosts itself in `runtime`: said once, before it attaches. ROME VI's own game
/// client never says it.
pub fn hosts_itself_in(runtime: Runtime) {
    let _ = OTHER_RUNTIME.set(runtime);
}

/// The other runtime the framework hosts itself in; none in ROME VI's own game client.
pub fn other_runtime() -> Option<&'static Runtime> {
    OTHER_RUNTIME.get()
}

/// What is peculiar to the runtime this game runs in.
pub fn runtime() -> &'static Description {
    other_runtime().map_or_else(own_client, |runtime| runtime.description)
}

/// What the framework may do in this game run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Everything it does on a server.
    Online,
    /// Single player: it places nothing in the game and runs nothing of a server's; the player's
    /// own overlay alone is there.
    Idle,
    /// A server was chosen, but this run would write to the player's own saves: idle, and why.
    Refused,
}

/// The rule: ROME VI's own game client is always online. As a mod, only a run that was started into
/// a server, with its saves in ROME VI's home and not in the player's folder.
pub fn role(other: bool, server: Option<&str>, saves: Option<&Path>, home: Option<&Path>) -> Role {
    if !other {
        return Role::Online;
    }
    if server.is_none_or(str::is_empty) {
        return Role::Idle;
    }
    let apart = |saves: &Path, home: &Path| {
        let plain = |path: &Path| {
            path.is_absolute() && !path.components().any(|part| part.as_os_str() == "..")
        };
        plain(saves) && plain(home) && saves != home && saves.starts_with(home)
    };
    match (saves, home) {
        (Some(saves), Some(home)) if apart(saves, home) => Role::Online,
        _ => Role::Refused,
    }
}

/// The role of this game run.
pub fn current() -> Role {
    role(
        other_runtime().is_some(),
        settings::server().as_deref(),
        settings::path(&runtime().folders.data).as_deref(),
        settings::home().as_deref(),
    )
}

/// Not said yet, as signed, not as signed.
const UNCHECKED: u8 = 0;
const SIGNED: u8 = 1;
const WRONG: u8 = 2;
static PROGRAMS: AtomicU8 = AtomicU8::new(UNCHECKED);

/// The mod's first DLL checked the programs of this version: whether all are as signed.
pub fn programs_checked(signed: bool) {
    PROGRAMS.store(if signed { SIGNED } else { WRONG }, Ordering::Release);
}

/// Whether the framework may start its programs: as a mod only once they were found as signed.
pub fn may_start_programs() -> bool {
    other_runtime().is_none() || PROGRAMS.load(Ordering::Acquire) == SIGNED
}

/// The files of this version that are signed and run outside the game, each with its SHA-256 in hex.
static SIGNED_FILES: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

/// The mod's first DLL says that `path` is signed with this SHA-256.
pub fn file_is_signed(path: PathBuf, sha256: String) {
    let mut files = SIGNED_FILES.lock().unwrap_or_else(|e| e.into_inner());
    files.insert(path, sha256);
}

/// The signed files in `folder`, and in no folder below it: each with its SHA-256.
pub fn signed_in(folder: &Path) -> BTreeMap<PathBuf, String> {
    let files = SIGNED_FILES.lock().unwrap_or_else(|e| e.into_inner());
    let here = files
        .iter()
        .filter(|(path, _)| path.parent() == Some(folder));
    here.map(|(path, sha256)| (path.clone(), sha256.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_a_mod_it_is_idle_until_a_server_is_chosen_and_never_plays_on_the_players_saves() {
        let home = std::env::temp_dir().join("ROME VI");
        let ours = home.join("saves").join("world");
        let players = std::env::temp_dir().join("the runtime");
        let server = Some("203.0.113.4:46060");
        // ROME VI's own client: as always.
        assert_eq!(role(false, None, None, None), Role::Online);
        assert_eq!(role(false, server, Some(&players), None), Role::Online);
        // A mod in single player.
        assert_eq!(role(true, None, Some(&ours), Some(&home)), Role::Idle);
        assert_eq!(role(true, Some(""), Some(&ours), Some(&home)), Role::Idle);
        // A mod started into a server.
        assert_eq!(role(true, server, Some(&ours), Some(&home)), Role::Online);
        for saves in [
            None,
            Some(players.clone()),
            Some(home.clone()),
            Some(home.join("..").join("the runtime")),
            Some("saves".into()),
        ] {
            assert_eq!(
                role(true, server, saves.as_deref(), Some(&home)),
                Role::Refused,
                "{saves:?}"
            );
        }
        assert_eq!(role(true, server, Some(&ours), None), Role::Refused);
    }

    #[test]
    fn in_our_own_client_the_programs_start_without_a_check() {
        assert_eq!(other_runtime(), None);
        assert!(may_start_programs());
    }
}
